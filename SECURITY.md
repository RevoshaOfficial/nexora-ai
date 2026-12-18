# Nexora AI security

There is no supported production release yet. The development client can read a screen and perform input when authorized. Only use disposable fixtures during validation.

## Report privately

Use the repository's [Security page](https://github.com/RevoshaOfficial/nexora-ai/security) if private reporting is available. Otherwise request a private contact from the maintainer without posting vulnerability details. Avoid public reproduction steps for unresolved vulnerabilities. Include the revision, platform, impact and a sanitized synthetic reproduction through a private channel. Omit credentials, personal files, screen recordings and unredacted logs.

## Controls to preserve

- Keep the local service bound to intended local interfaces. Verify launch ownership before trusting a session. Restrict credentials to the selected recipient. Test unexpected listeners, restarts and rejected proofs.
- Treat web pages, documents, screenshots, accessibility text and model output as untrusted data. Validate actions independently. Require confirmation for significant external, sensitive, destructive, irreversible and financial effects. Audit inherited confirmation settings before release.
- Use app and process identity, fresh observations and explicit capture scope. Hold ambiguous frames. Verify the actual encoded output and separate Accessibility payloads. Respect user input, revoked permissions, cancellation and double Escape. Release all held inputs.
- Pin dependencies and CI actions. Check lock integrity, full Git history, advisories and license obligations. Keep signing and update keys outside the repository. Require signed, verified updates and a rollback test before enabling distribution.

See [privacy](PRIVACY.md), [known issues](KNOWN_ISSUES.md) and [test evidence](PROJECT_STATUS.md). These checks are engineering requirements. The release review remains open.
