# Checklist

These are the open items for this repo.

- [ ] V1 (security design L5): the package creates one operating-system user per module service (for example a sysusers.d entry) and the service files run each module under its own user, so a module service cannot read another module's data folder; the starter starts the services under those users.
- [ ] 21.12. Deb installed state versus file version when the Source field differs · a deb whose Source field carries another version ends in not-as-asked (safe side), and this is not tested on a real deb
- [ ] 21.12. Prove dpkg-deb field reading and version stripping in a Debian container · the deb version parsing is proven only against fakes; a real .deb has not been read
- [ ] 21.12. Uninstall passed unchecked name to apt-get remove · the installer in use only sends installed names (code reading, apt not run); remove_deb itself passes the name unchecked, and the new deb object asks the system first and checks the name (started)
