# Old and new mail servers for the TLS scenarios of docs/SECURITY.md §3.5.
FROM alpine:3.20
RUN apk add --no-cache dovecot postfix openssl \
 && adduser -D -s /sbin/nologin mailbox
COPY start.sh /start.sh
CMD ["sh", "/start.sh"]
