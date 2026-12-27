# Security

## Reporting a vulnerability

Do not open a public *issue*. Preferably use the **Report a vulnerability** button in the repository's [Security](https://github.com/KunaiCorp/Kanto/security) tab, or write to <kunai-technology@proton.me>.

State the Kanto version and the Windows version, the steps to reproduce and the observed impact. The log `%LOCALAPPDATA%\Kanto\journal.log` **contains the dictated text**: remove anything private before attaching an excerpt.

Kanto is maintained by a single person: an acknowledgement is sent within 14 days, with no guaranteed time to fix.

## Supported versions

Only the latest released version receives fixes.

## The following are notably vulnerabilities

- voice or dictated text leaving the machine;
- a downloaded model accepted despite an incorrect SHA-256 hash;
- exposure of the proxy password;
- privilege escalation through the application or its installer.
