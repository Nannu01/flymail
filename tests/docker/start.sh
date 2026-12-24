#!/bin/sh
# One Dovecot per scenario, and a Postfix with old TLS that signs in through Dovecot.
# Account: prova@example.it / prova (exists only in here).
set -eu
mkdir -p /etc/test && cd /etc/test

openssl dhparam -dsaparam -out dh1024.pem 1024 2>/dev/null
openssl dhparam -dsaparam -out dh2048.pem 2048 2>/dev/null
for name in ca other; do
  openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout $name.key -out $name.crt \
    -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost" 2>/dev/null
done

# TLS limits come from OpenSSL's own configuration: Dovecot can only set the minimum.
openssl_conf() { # file, options
  cat > "$1" <<CONF
openssl_conf = init
[init]
ssl_conf = ssl
[ssl]
system_default = limits
[limits]
$2
CONF
}
openssl_conf dhe.cnf "MaxProtocol = TLSv1.2"
openssl_conf old.cnf "MinProtocol = TLSv1
MaxProtocol = TLSv1
CipherString = ALL:@SECLEVEL=0"
openssl_conf modern.cnf "MinProtocol = TLSv1.2"

instance() { # name, port, plain port, openssl.cnf, certificate, dh, minimum, ciphers
  mkdir -p "/run/$1" "/home/vmail/$1"
  chown mailbox "/home/vmail/$1"
  cat > "$1.conf" <<CONF
base_dir = /run/$1
instance_name = $1
log_path = /dev/stderr
import_environment = OPENSSL_CONF=/etc/test/$4
protocols = imap
ssl = yes
ssl_cert = </etc/test/$5.crt
ssl_key = </etc/test/$5.key
ssl_dh = </etc/test/$6.pem
ssl_min_protocol = $7
ssl_cipher_list = $8
disable_plaintext_auth = no
auth_mechanisms = plain login
mail_location = maildir:~/mail
passdb {
  driver = static
  args = password=prova
}
userdb {
  driver = static
  args = uid=mailbox gid=mailbox home=/home/vmail/$1
}
namespace inbox {
  inbox = yes
  mailbox Drafts {
    auto = subscribe
    special_use = \Drafts
  }
  mailbox Sent {
    auto = subscribe
    special_use = \Sent
  }
  mailbox Trash {
    auto = subscribe
    special_use = \Trash
  }
}
service imap-login {
  inet_listener imap {
    port = $3
  }
  inet_listener imaps {
    port = $2
    ssl = yes
  }
}
service auth {
  unix_listener /var/spool/postfix/private/$1 {
    mode = 0666
  }
}
CONF
  OPENSSL_CONF=/etc/test/$4 dovecot -c "/etc/test/$1.conf"
}
instance dhe 9931 1431 dhe.cnf ca dh1024 TLSv1.2 'DHE-RSA-AES256-GCM-SHA384:@SECLEVEL=0'
instance old 9932 1432 old.cnf ca dh1024 TLSv1 'ALL:@SECLEVEL=0'
instance self 9933 1433 modern.cnf ca dh2048 TLSv1.2 'HIGH'
instance swapped 9934 1434 modern.cnf other dh2048 TLSv1.2 'HIGH'

# SMTP: TLS 1.0 and AUTH LOGIN only on 4651, TLS 1.2 on 4652; local mail goes to the inbox of
# the "self" instance.
postconf -e "maillog_file=/dev/stdout" "myhostname=localhost" "mydestination=" \
  "virtual_mailbox_domains=example.it" "virtual_mailbox_base=/home/vmail/self" \
  "virtual_mailbox_maps=static:mail/" "virtual_uid_maps=static:$(id -u mailbox)" \
  "virtual_gid_maps=static:$(id -g mailbox)" "virtual_minimum_uid=100" \
  "smtpd_tls_cert_file=/etc/test/ca.crt" "smtpd_tls_key_file=/etc/test/ca.key" \
  "smtpd_sasl_type=dovecot" "smtpd_sasl_path=private/self" "smtpd_sasl_auth_enable=yes" \
  "smtpd_relay_restrictions=permit_sasl_authenticated,reject" "inet_interfaces=all" \
  "compatibility_level=3.6"
postconf -M "4651/inet=4651 inet n - n - - smtpd"
postconf -P "4651/inet/smtpd_tls_wrappermode=yes" "4651/inet/smtpd_tls_protocols=TLSv1" \
  "4651/inet/smtpd_tls_mandatory_protocols=TLSv1" \
  "4651/inet/tls_medium_cipherlist=ALL:@SECLEVEL=0" \
  "4651/inet/smtpd_sasl_mechanism_filter=login"
postconf -M "4652/inet=4652 inet n - n - - smtpd"
postconf -P "4652/inet/smtpd_tls_wrappermode=yes"
postfix start
echo READY
exec sleep infinity
