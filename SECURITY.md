# Security

Report vulnerabilities through GitHub's private vulnerability reporting, not in a public
issue. Only the latest release is supported.

What Afterdisk promises, and what therefore counts as a vulnerability if broken:

- It never writes to, moves or deletes the files it analyses, and never reads their contents.
  The one exception is GhostTrace, which reads the system's own lists of environment
  variables (`/etc/environment`, `environment.d`, the registry). Values are never stored:
  only names, and `PATH` folders. While a session is open it also keeps salted fingerprints
  of the values, which are deleted when it ends. Command arguments are not stored.
- It makes no network connections.
- It does not ask for elevated privileges. To name the program that has a file open, it looks
  at the open files of your own processes; it does not read their memory.
- History stays in one per-user folder. On Unix that folder is readable only by its
  owner, because file names are personal data.
- Names found on disk are untrusted: they must not be able to inject terminal escapes,
  HTML in reports, or script in the interface.
- Report anonymization replaces names. A leak of a personal name is a bug worth reporting.

History is not encrypted: anyone with access to your account can read it.
