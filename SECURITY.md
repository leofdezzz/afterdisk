# Security

Report vulnerabilities through GitHub's private vulnerability reporting, not in a public
issue. Only the latest release is supported.

What Afterdisk promises, and what therefore counts as a vulnerability if broken:

- It never writes to, moves or deletes the files it analyses, and never reads their contents.
- It makes no network connections.
- It does not ask for elevated privileges.
- History stays in one per-user folder. On Unix that folder is readable only by its
  owner, because file names are personal data.
- Names found on disk are untrusted: they must not be able to inject terminal escapes,
  HTML in reports, or script in the interface.
- Report anonymization replaces names. A leak of a personal name is a bug worth reporting.

History is not encrypted: anyone with access to your account can read it.
