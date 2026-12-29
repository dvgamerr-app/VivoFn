# VivoFn

VivoFn brings the special keys on the ASUS Vivobook Pro 15 K6500ZE back to Windows. The Rust program uses the ATKACPI driver already on the computer. It does not install ASUS utilities or replace drivers.

## ติดตั้งบน Windows x64

1. ปิด VivoFn รุ่นพกพา ถ้าเปิดอยู่ แล้วดาวน์โหลด [VivoFn-Setup-x64.msi](https://github.com/dvgamerr-app/VivoFn/releases/latest/download/VivoFn-Setup-x64.msi)
2. ตรวจสอบ [SHA-256](https://github.com/dvgamerr-app/VivoFn/releases/latest/download/SHA256SUMS) ดับเบิลคลิกไฟล์ .msi และยืนยันสิทธิ์ผู้ดูแลระบบเฉพาะเมื่อต้องการติดตั้ง แพ็กเกจนี้ยังไม่ได้เซ็นด้วยใบรับรองผู้เผยแพร่
3. หาก Windows เตือนว่า VivoFn กำลังใช้งานไฟล์อยู่ระหว่างอัปเดต ให้เลือก **Ignore** หรือ **Continue** หากมี ตัวติดตั้งจะหยุด service ก่อนเปลี่ยนไฟล์ และรอให้ตัวรับปุ่มเดิมออก
4. ในเมนู Start เปิด **VivoFn Status** เพื่อตรวจว่า Service ขึ้น running และ Hotkeys ขึ้น connected หากยังไม่เชื่อมต่อให้เปิด **VivoFn** ในเมนู Start หรือออกจากระบบแล้วเข้าใหม่

ตัวติดตั้งตรวจ BaseBoardProduct รุ่น K6500ZE และติดตั้งลง Program Files ต้องมีไดรเวอร์ ATKACPI เดิม ใช้ Windows 11 รุ่น 24H2 ขึ้นไปสำหรับฟังก์ชันทัชแพด ไม่ต้องลง Rust บนเครื่องที่ใช้งาน

| ปุ่มลัด | สิ่งที่ทำ | ปุ่มสำรอง |
|---|---|---|
| Fn+Esc | สลับระหว่างปุ่มลัดก่อนกับ F1–F12 ก่อน | |
| F6 | เปิดหรือปิดทัชแพด | Ctrl+Alt+T |
| F7 | วนไฟคีย์บอร์ด 0–3 | Ctrl+Alt+K |
| F9 | ปิดหรือเปิดเสียงไมค์เริ่มต้น ไฟติดเมื่อปิดเสียง | Ctrl+Alt+M |
| F10 | ปิดหรือเปิดอุปกรณ์กล้องในตัว ไฟติดเมื่อปิด | |
| F12 | เปิดหรือซ่อนแผงตั้งค่าพัดลมและแบต | Ctrl+Alt+S |

เมื่อเลือก Hotkeys first ให้กด F6 เดี่ยว ๆ เพื่อสลับทัชแพด และกด Fn+F6 เพื่อส่ง F6 ไปยังแอป เมื่อเลือก F1–F12 first ให้ทำกลับกัน หากยังไม่เคยเลือกโหมด โปรแกรมจะคงโหมดที่เครื่องตั้งไว้ตอนเริ่ม บน BIOS K6500ZE.303 ค่าอ่านกลับไม่เปลี่ยนตามโหมด จึงจำคำสั่งล่าสุดไว้ใน `%LOCALAPPDATA%\VivoFn\fn-session.txt` สำหรับการสลับครั้งถัดไปภายในการบูตครั้งเดียว

### แผงตั้งค่า (Fn+F12)

กดปุ่มในแผงครั้งเดียว ค่าจะเปลี่ยนและถูกจำไว้ทันที ซ่อนแผงได้ด้วย Fn+F12, Esc หรือคลิกที่อื่น ใช้ปุ่มลูกศรแทนเมาส์ได้

- **ภาษา** EN หรือ ไทย ที่มุมล่างขวา ใช้กับแผง ข้อความตอนกดปุ่มลัด และ VivoFn Status ค่าเริ่มต้นเป็นอังกฤษ
- **พัดลม** (Fan) เงียบ, ปกติ หรือ แรง พร้อมรอบพัดลม CPU และ GPU
- **ชาร์จแบตไม่เกิน** (Charge limit) 60%, 80% หรือ 100% firmware ไม่บอกค่าที่ตั้งอยู่ แผงจึงแสดงค่าที่เลือกใน VivoFn ครั้งล่าสุด และยังไม่เลือกปุ่มใดจนกว่าจะกดครั้งแรก

### จำสถานะหลังรีสตาร์ต

VivoFn บันทึกค่าล่าสุดไว้ใน `config.toml` ข้าง `VivoFn.exe` (ปกติคือ `C:\Program Files\VivoFn\config.toml`) service คืนค่าไฟคีย์บอร์ด โหมด Fn พัดลม และลิมิตแบตตั้งแต่เปิดเครื่องโดยไม่ต้องลงชื่อเข้าใช้ ส่วนไมค์กับทัชแพดคืนค่าหลังลงชื่อเข้าใช้ ทุกผู้ใช้ในเครื่องใช้ค่าชุดเดียวกัน

```toml
mic_muted = false
touchpad = true
keyboard_light = 2          # 0-3
fn_mode = "hotkeys"         # "hotkeys", "f1-f12"
fan_mode = "quiet"          # "quiet", "normal", "performance"
charge_limit = 80           # 60, 80, 100
language = "en"             # "en", "th"
```

แก้ไฟล์ด้วย Notepad ได้ มีผลหลังรีสตาร์ต service สร้างไฟล์นี้และเปิดสิทธิ์เขียนให้ผู้ใช้เฉพาะไฟล์นี้ไฟล์เดียว โฟลเดอร์โปรแกรมยังถูกป้องกันตามปกติ

- **ไมค์ (F9)** ถ้าปิดเสียงไว้จะปิดเสียงไมค์เริ่มต้นให้อีกครั้ง โปรแกรมจะไม่เปิดเสียงไมค์ให้เองตอนเริ่ม
- **ทัชแพด (F6)** คืนค่าเปิดหรือปิด รวมถึงค่าที่เปลี่ยนใน Windows Settings ขณะ VivoFn ทำงาน
- **ไฟคีย์บอร์ด (F7)** และ **โหมด Fn (Fn+Esc)** คืนค่าที่เลือกด้วยปุ่มครั้งล่าสุด
- **พัดลมและลิมิตแบต (F12)** คืนค่าตอนเปิดเครื่องและหลังเครื่องตื่นจากสลีป ก่อน service เริ่มทำงาน แบตอาจชาร์จเกินลิมิตชั่วคราว
- **กล้อง (F10)** Windows จำสถานะปิดอุปกรณ์ไว้เอง VivoFn จึงไม่สั่งซ้ำและไม่ขึ้น UAC ตอนเริ่ม

หากต้องการล้างค่าที่จำไว้ ให้ลบเนื้อหาใน `config.toml` แล้วบันทึก ไฟล์นี้คงอยู่หลังอัปเดตหรือถอนโปรแกรม

F9 มีผลเฉพาะอุปกรณ์ไมค์เริ่มต้นของ Windows ปุ่ม mute ในแอปประชุมอาจแยกกัน F10 ใช้ PnPUtil ของ Windows เพื่อสลับอุปกรณ์กล้อง Sonix รุ่นที่รองรับทั้งระบบ อาจขึ้น UAC การปิดกล้องจะคงอยู่แม้ถอนโปรแกรม เปิดกลับได้ใน Device Manager → Cameras → Integrated Camera → Enable device หากสงสัยให้ตรวจสถานะจริงใน Windows

## Service and desktop agent

- Windows starts **VivoFn Hotkeys** (service name `VivoFn`) automatically as LocalSystem. It initializes the ATK interface and restores the firmware settings from `config.toml` at boot and after resume, before anyone signs in. Hotkeys work after sign-in. It retries if the driver is still loading.
- Windows starts the desktop agent at sign-in via the machine Run key. It listens directly for `AsusAtkWmiEvent` with an ATKACPI fallback. The active console session handles the hotkeys, touchpad, LEDs and on-screen feedback. **Connected** in VivoFn Status indicates an open firmware subscription. VivoFn Status shows the most recent action or listener error from `%LOCALAPPDATA%\VivoFn\last-action.txt`. This file is overwritten on startup and after each action.
- Updates stop the service through ServiceControl before removing the old MSI. The agent monitors the service and exits when it stops. After verifying that the service stopped, the installer waits up to two seconds for each remaining desktop listener, then ends only a stuck instance at the installed Program Files path. This covers the disconnected 0.6.1 agent. Portable copies are left alone.
- Windows Installer writes diagnostic logs to `%TEMP%\MSI*.LOG`. After a manual service restart, relaunch VivoFn from Start.
- Uninstall **VivoFn** through Settings → Apps → Installed apps. Windows Installer removes the service, Run entry, shortcuts and program file. Previous portable builds and your last device settings are retained.

## Build from source

Use Windows x64, a Rust GNU toolchain with Cargo, PowerShell and Windows Installer. No third-party crates or external packaging tools are needed. The included build script uses the Windows Installer COM API and MakeCab.

```powershell
.\packaging\Build-Msi.ps1
```

The ignored tests change real hardware: the keyboard light, touchpad or fan mode, which they restore, and the charge limit, which `hidden_panel_applies_clicks_and_keys` leaves at 100%. Run them only on the target machine when it is idle. The script runs the tests and writes the verified MSI and SHA-256 file to `target/package/`. These generated files stay out of Git.

## Publish a release

Update the version in `Cargo.toml`, refresh `Cargo.lock` with `cargo check --offline`, and commit both files. Use a stable numeric version such as `1.0.0`. The release workflow checks that the tag matches the crate version. The MSI ProductCode is derived from that version and the UpgradeCode stays fixed.

```powershell
git tag -a v1.0.0 -m "VivoFn 1.0.0"
git push --atomic origin main refs/tags/v1.0.0
```

[GitHub Actions](https://github.com/dvgamerr-app/VivoFn/actions/workflows/release.yml) builds the Windows x64 MSI and checks its contents. [git-cliff](https://git-cliff.org/) uses `cliff.toml` and the complete Git history to generate notes for this tag and a [full changelog](https://github.com/dvgamerr-app/VivoFn/releases/latest/download/CHANGELOG.md). Each [GitHub Release](https://github.com/dvgamerr-app/VivoFn/releases) includes the installer, `SHA256SUMS` and `CHANGELOG.md`. Use descriptive commit subjects because each one appears in the release notes.

### Diagnostics

```powershell
Get-Service VivoFn
& "$env:ProgramFiles\VivoFn\VivoFn.exe" --status | Out-String
& "$env:ProgramFiles\VivoFn\VivoFn.exe" --info
```

For portable use, run the executable without arguments before installing the service. Use `--probe` to inspect firmware events, `--hotkeys-first` or `--fkeys-first` to explicitly choose a keyboard layer. Use `--panel` to open the settings panel without the hotkey agent. Avoid running a portable copy at the same time as the installed service.

### Technical references

[Windows service sessions](https://learn.microsoft.com/en-us/windows/win32/services/interactive-services) · [Touchpad control](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/touchpad-enable-or-disable-toggle-button) · [PnPUtil](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pnputil-command-syntax) · [ASUS ACPI identifiers](https://github.com/seerge/g-helper/blob/main/app/AsusACPI.cs)
