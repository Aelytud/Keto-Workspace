import { createApiClient } from '@aelytud/kronos-ui';

/** Pages for people who are not signed in: the sign-in itself and the invitation of a guest. */
export const isPublicPage = (path: string): boolean => path.startsWith('/login') || path.startsWith('/invite/');

/**
 * The one HTTP client of the app (problem+json errors, 401 -> /login).
 */
export const api = createApiClient({
  onUnauthorized: () => {
    const { pathname, search } = window.location;
    if (!isPublicPage(pathname)) window.location.assign(`/login?return_to=${encodeURIComponent(pathname + search)}`);
  }
});
