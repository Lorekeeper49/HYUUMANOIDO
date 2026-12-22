// Runs just before the installers are made (`beforeBundleCommand` in
// tauri.conf.json): measures the built program and writes the texts that tell
// the user how much disk space it needs, for the NSIS (.exe) and WiX (.msi)
// installers. The files land in target/installer/ and are never committed.

import { existsSync, mkdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const target = join(dirname(fileURLToPath(import.meta.url)), "../../target");
const profile = process.env.TAURI_ENV_DEBUG === "true" ? "debug" : "release";
const triple = process.env.TAURI_ENV_TARGET_TRIPLE ?? "";
const exe = [join(target, triple, profile, "hyuumanoido.exe"), join(target, profile, "hyuumanoido.exe")]
  .filter((p) => existsSync(p))
  .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
if (!exe) throw new Error(`the program was not found in ${join(target, profile)}`);

// Rounded up, with 1 MB for the uninstaller and shortcuts.
const mb = Math.ceil(statSync(exe).size / 1048576) + 1;
const out = join(target, "installer");
mkdirSync(out, { recursive: true });

// NSIS: used by src-tauri/installer/hooks.nsh.
writeFileSync(join(out, "size.nsh"), `!define SPACE_NEEDED_MB "${mb}"\n`);

// WiX: [SPACEAVAILABLELINE] is filled in by src-tauri/installer/space.wxs.
const wxl = (id, text) => `  <String Id="${id}" Overridable="no">${text}</String>\n`;
writeFileSync(
  join(out, "en-US.wxl"),
  `<WixLocalization Culture="en-us" xmlns="http://schemas.microsoft.com/wix/2006/localization">\n` +
    wxl("WelcomeDlgDescription", `Setup will install [ProductName] on your computer.&#13;&#10;&#13;&#10;Disk space needed: ${mb} MB&#13;&#10;[SPACEAVAILABLELINE]&#13;&#10;&#13;&#10;Click Next to continue or Cancel to exit.`) +
    wxl("InstallDirDlgDescription", `[ProductName] needs ${mb} MB of disk space.`) +
    `</WixLocalization>\n`,
);
console.log(`Installer: ${mb} MB of disk space needed (${exe})`);
