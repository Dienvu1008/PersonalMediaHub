# Security notes

- Only `http` and `https` URLs with no embedded credentials are accepted.
- Every redirect hop is validated; private, loopback and link-local targets are blocked unless the user enables LAN downloads.
- Server-supplied file names are reduced to one sanitized path component (no separators, no `..`, no Windows reserved names, bounded length).
- Downloads go to a `.part` file and are published only after size (and optional SHA-256) checks. Existing files are never overwritten (`name (1).ext`).
- Error text shown or logged has URL query strings removed.
- The app does not implement DRM circumvention, paywall or login bypass, or cookie extraction. Site adapters report what is permitted and nothing more.
- No secrets belong in the repository. `.gitignore` excludes keystores, `.env` and local databases.

Report vulnerabilities by opening a private security advisory on the GitHub repository.
