# Security policy

## Report a vulnerability

Please report security problems privately through GitHub's private
vulnerability reporting: open the repository's
[Security tab](https://github.com/mars-shal/Quill/security) and choose
**Report a vulnerability**. Don't open a public issue or pull request for it.

Include what you found, the steps to reproduce it, the version or build number
you tested and the operating system. If you can, say what an attacker would gain.

We'll acknowledge the report, look into it and tell you what we decide. This is a
small open-source project, so we can't promise a fixed response time.

## Supported versions

kahku has no stable, versioned release yet. Builds are published from `main` by
CI, numbered by run. Only the latest build of each app and `main` itself get
security fixes.

## Scope

Reports we most want to hear about:

- Escapes from the editor or export sanitization (script injection through imported or exported documents).
- Exposure of provider API keys or other credentials, which are meant to stay in the operating system's credential store.
- Problems in the update path of the native app, such as accepting an unsigned update.
- Data leaving the machine when it shouldn't.

Vulnerabilities in a third-party dependency, such as SearXNG, are best reported
to that project. Tell us too if kahku's use of it makes the problem worse.
