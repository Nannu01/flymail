/** What must be listening before the backend tells what it kept aside for the page: a `mailto:`
 * link, a notification, something shared by another app. */
const pending: Promise<unknown>[] = [];

export function mustListen(subscription: Promise<unknown>) {
  pending.push(subscription.catch(() => undefined));
}

export const listening = () => Promise.all(pending);
