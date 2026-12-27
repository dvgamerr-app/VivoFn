# VivoFn

VivoFn brings the special keys on the ASUS Vivobook Pro 15 K6500ZE back to Windows. The Rust program uses the ATKACPI driver already on the computer. It does not install ASUS utilities or replace drivers.

## ติดตั้งบน Windows x64

1. ปิดหน้าต่าง VivoFn รุ่นเดิมก่อนติดตั้ง ดาวน์โหลด [VivoFn-Setup-x64.msi](dist/VivoFn-Setup-x64.msi) หรือแตก ZIP ทั้งโฟลเดอร์แล้วเปิด **Setup.cmd** เพื่อตรวจการเชื่อมต่อหลังติดตั้ง
2. ตรวจสอบ [SHA-256](dist/SHA256SUMS) และยืนยันสิทธิ์ผู้ดูแลระบบเฉพาะเมื่อต้องการติดตั้ง แพ็กเกจนี้ยังไม่ได้เซ็นด้วยใบรับรองผู้เผยแพร่
3. ในเมนู Start เปิด **VivoFn Status** เพื่อตรวจว่า service ขึ้น Running และ Desktop agent ขึ้น Connected หากยังไม่เชื่อมต่อให้เปิด **VivoFn** ในเมนู Start หรือออกจากระบบแล้วเข้าใหม่

ตัวติดตั้งตรวจ BaseBoardProduct รุ่น K6500ZE และติดตั้งลง Program Files ต้องมีไดรเวอร์ ATKACPI เดิม ใช้ Windows 11 รุ่น 24H2 ขึ้นไปสำหรับฟังก์ชันทัชแพด ไม่ต้องลง Rust บนเครื่องที่ใช้งาน

| ปุ่มลัด | สิ่งที่ทำ | ปุ่มสำรอง |
|---|---|---|
| Fn+Esc | สลับระหว่างปุ่มลัดก่อนกับ F1–F12 ก่อน | |
| F6 | เปิดหรือปิดทัชแพด | Ctrl+Alt+T |
| F7 | วนไฟคีย์บอร์ด 0–3 | Ctrl+Alt+K |
| F9 | ปิดหรือเปิดเสียงไมค์เริ่มต้น ไฟติดเมื่อปิดเสียง | Ctrl+Alt+M |
| F10 | ปิดหรือเปิดอุปกรณ์กล้องในตัว ไฟติดเมื่อปิด | |
| F12 | เปิด Windows Settings | Ctrl+Alt+S |

เมื่อเลือก Hotkeys first ให้กด F6 เดี่ยว ๆ เพื่อสลับทัชแพด และกด Fn+F6 เพื่อส่ง F6 ไปยังแอป เมื่อเลือก F1–F12 first ให้ทำกลับกัน โปรแกรมคงโหมดที่เครื่องตั้งไว้ตอนเริ่ม บน BIOS K6500ZE.303 ค่าอ่านกลับไม่เปลี่ยนตามโหมด จึงจำคำสั่งล่าสุดไว้ใน `%LOCALAPPDATA%\VivoFn\fn-session.txt` สำหรับการสลับครั้งถัดไปภายในการบูตครั้งเดียว

F9 มีผลเฉพาะอุปกรณ์ไมค์เริ่มต้นของ Windows ปุ่ม mute ในแอปประชุมอาจแยกกัน F10 ใช้ PnPUtil ของ Windows เพื่อสลับอุปกรณ์กล้อง Sonix รุ่นที่รองรับทั้งระบบ อาจขึ้น UAC การปิดกล้องจะคงอยู่แม้ถอนโปรแกรม เปิดกลับได้ใน Device Manager → Cameras → Integrated Camera → Enable device หากสงสัยให้ตรวจสถานะจริงใน Windows

## Service and desktop agent

- Windows starts **VivoFn Hotkeys** (service name `VivoFn`) automatically as LocalSystem. It initializes the ATK interface, subscribes to firmware events, and forwards only recognized hotkey codes over a local, outbound-only named pipe. There is no service command interface.
- Windows starts the desktop agent at sign-in via the machine Run key. It checks the server PID against the Service Control Manager. The active console session handles user settings, on-screen feedback, LEDs and the four fallback shortcuts. The service does not capture camera images, audio, or typed text.
- **Setup.cmd** checks the service link. MSI diagnostics are in `%TEMP%\VivoFn-setup.log`. The desktop agent exits when the service stops normally. After a manual service restart, relaunch VivoFn from Start. If a previous portable version is still running, close it first.
- Uninstall **VivoFn** through Settings → Apps → Installed apps. Windows Installer removes the service, Run entry, shortcuts and program file. Previous portable builds and your last device settings are retained.

## Build from source

Use Windows x64, a Rust GNU toolchain with Cargo, PowerShell and Windows Installer. No third-party crates or external packaging tools are needed. The included build script uses the Windows Installer COM API and MakeCab.

```powershell
cargo test --offline --locked
.\packaging\Build-Msi.ps1
```

The named-pipe integration test needs a normal interactive Windows session. The two ignored tests physically change the keyboard light or touchpad and restore the original state. Run them only on the target machine when it is idle. When preparing a new MSI release, increment the Cargo version, assign a new ProductCode in the packaging script, and retain the UpgradeCode.

### Diagnostics

```powershell
Get-Service VivoFn
& "$env:ProgramFiles\VivoFn\VivoFn.exe" --status | Out-String
& "$env:ProgramFiles\VivoFn\VivoFn.exe" --info
```

For portable use, run the executable without arguments before installing the service. Use `--probe` to inspect firmware events, `--hotkeys-first` or `--fkeys-first` to explicitly choose a keyboard layer. Avoid running a portable copy at the same time as the installed service.

### Technical references

[Windows service sessions](https://learn.microsoft.com/en-us/windows/win32/services/interactive-services) · [Touchpad control](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/touchpad-enable-or-disable-toggle-button) · [PnPUtil](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pnputil-command-syntax) · [ASUS ACPI identifiers](https://github.com/seerge/g-helper/blob/main/app/AsusACPI.cs)
