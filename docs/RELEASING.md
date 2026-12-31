# Publishing GlowTray

Create an empty GitHub repository, then run these commands from the project folder. These commands use your connected GitHub account.

```powershell
git remote add origin https://github.com/malikkamran/GlowTray.git
git push -u origin main
```

Check the **Actions** tab for the Windows test result. To publish the first release, push the version tag.

```powershell
git tag -a v1.2.0 -m "GlowTray 1.2.0"
git push origin v1.2.0
```

GitHub Actions creates the release and attaches the setup program, portable ZIP, application executable and SHA-256 checksums. The publishing job uses GitHub's built-in token. Allow Actions on the repository. The release job requests write access to repository contents only for tag pushes.

For later releases, update the version in Cargo.toml, the GlowTray entry in Cargo.lock and the version resource in glow.rc. Run the locked tests and package script, commit, push main and push a matching new tag. Check the generated assets before sharing the release.

## Smoke test

1. Install on a Windows x64 test machine, verify the Start menu entry, then open the tray menu.
2. Check the voice files are beside GlowTray.exe and use the live microphone test.
3. Configure the strip and room switch locally. Check a strip color, reconnect, room power and reset to white.
4. Test an upgrade, then uninstall. Check the shortcuts and application files are gone. User settings stay under AppData.
