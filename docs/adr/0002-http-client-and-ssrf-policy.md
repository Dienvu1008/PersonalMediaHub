# ADR 0002: reqwest with manual redirects and a filtering DNS resolver

Status: accepted.

Decision: `reqwest` (rustls) with redirects disabled; the engine follows redirects itself and validates every hop (scheme, literal private IPs).
A custom DNS resolver drops loopback, private, link-local and CGNAT addresses, which also covers DNS rebinding because the check happens on the address actually connected to.

Private-network downloads (a NAS, a LAN server) are legitimate for a personal app, so the policy is a setting (`allow_private_network`, default off, read at engine start).
Tests use it to reach the local test server.

Query strings are stripped from error text before it reaches the UI or logs.
