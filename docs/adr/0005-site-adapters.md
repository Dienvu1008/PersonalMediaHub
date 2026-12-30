# ADR 0005: Source resolver and site adapters

Status: accepted.

`pmh_resolver` consults adapters in order; the first enabled adapter that accepts a URL inspects it.
If a site-specific adapter fails, the generic HTTP adapter is tried next, so plain file links keep working.
Adapters can be disabled at runtime without touching the downloader.

Generic HTTP: a `Range: bytes=0-0` GET reports size, type, file name (Content-Disposition), resume support (206 + validator) and detects HTML pages, which are never offered as downloads.

Site findings (no download mechanism is implemented for any of them):

| Site | What PMH does | Why |
|---|---|---|
| YouTube | Official oEmbed metadata; reports "embedded official player" playback; download unsupported | YouTube's Terms of Service forbid downloading outside YouTube's own features. |
| Zing MP3 | Public page title/image; download unsupported | Streams sit behind signed, session-bound endpoints; no public download interface for third-party apps. |
| NhacCuaTui | Public page title/image; download unsupported | Same situation as Zing MP3. |

PMH does not bypass DRM, sign-in, paywalls, signed URLs or site download restrictions.
The embedded YouTube player itself is not implemented yet: the capability is reported, but there is no player UI for it.
