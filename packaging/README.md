# Packaging

- `installer/checkmate.nsi`: Windows installer (NSIS), per user, optional Start menu / Desktop shortcuts and
  Explorer right-click "Open with CheckMate".
- `assemble.sh`: prepares `dist/CheckMate/` and builds `CheckMate_vX.Y.Z_Setup.exe` (used by the Release, can run
  locally).
- `examples/`: example pipeline profile `example_other_studio.json` (installed in `examples\`).

Installer details and release procedure: [docs/releasing.md](../docs/releasing.md).
