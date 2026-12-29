use std::{fs::OpenOptions, io, os::windows::io::AsRawHandle, ptr::null_mut};
use std::ffi::c_void;
use crate::lang::pick;

type Handle = *mut c_void;
#[link(name="kernel32")]
extern "system" {
    fn DeviceIoControl(h: Handle, op: u32, input: *const u32, len: u32,
        out: *mut u32, size: u32, used: *mut u32, overlapped: Handle) -> i32;
    fn CreateEventW(attrs: Handle, manual: i32, init: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(h: Handle, timeout: u32) -> u32;
    fn CloseHandle(h: Handle) -> i32;
}
#[link(name="user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, size: u32, data: *mut u32, flags: u32) -> i32;
}

fn error() -> String {io::Error::last_os_error().to_string()}

struct Atk(std::fs::File);
impl Atk {
    fn open() -> Result<Self,String> {
        OpenOptions::new().read(true).write(true).open(r"\\.\ATKACPI")
            .map(Self).map_err(|e| format!("ATKACPI: {e}"))
    }

    fn io(&self, op:u32, input:&[u32], size:u32) -> Result<u32,String> {
        let mut output = [0u32;16];
        let mut used = 0;
        let ok = unsafe { DeviceIoControl(self.0.as_raw_handle(),op,input.as_ptr(),
            std::mem::size_of_val(input) as u32,output.as_mut_ptr(),size,&mut used,null_mut()) };
        if ok == 0 { return Err(error()); }
        if used < 4 && op != 0x222400 { return Err("short ATKACPI reply".into()); }
        Ok(output[0])
    }

    fn level(&self) -> Result<u32,String> {
        let status=self.io(0x22240c,&[0x53545344,8,0x50021,0],64)?;
        decode_light(status)
    }
}

fn decode_light(status:u32) -> Result<u32,String> {
    let level=status & 0x7f;
    if status & 0x10000 == 0 || level > 3 {
        Err(format!("Unsupported keyboard light status {status:#x}"))
    } else { Ok(level) }
}

pub fn light(toggle:bool) -> Result<String,String> {
    let dev=Atk::open()?;
    let mut level=dev.level()?;
    if toggle {
        level=(level+1)%4;
        write_light(&dev,level)?;
    }
    Ok(light_text(level))
}
pub fn light_text(level:u32)->String{
    if level==0 {pick("Keyboard light: off","ไฟคีย์บอร์ด: ปิด").into()}
    else {format!("{} {level}/3",pick("Keyboard light: level","ไฟคีย์บอร์ด: ระดับ"))}
}
fn write_light(dev:&Atk,next:u32)->Result<(),String>{
    let result=dev.io(0x22240c,&[0x53564544,8,0x50021,0x80|next],64)?;
    if result != 1 {return Err(format!("Light command returned {result:#x}"));}
    std::thread::sleep(std::time::Duration::from_millis(90));
    let level=dev.level()?;
    if level!=next {return Err(format!("Expected light {next}, read {level}"));}
    Ok(())
}
pub fn light_level()->Result<u32,String>{Atk::open()?.level()}
pub fn set_light(level:u32)->Result<(),String>{
    // Write even if the level matches: the readback may outlive the real light.
    write_light(&Atk::open()?,level)
}

// K6500ZE.303 DSDT: WMNB.DEVS passes 0x110019 to FANL and 0x120057 to SRSC.
// 0 = standard, 1 = whisper, 2 = performance. DSTS returns the mode in the low
// byte. The charge limit has no readback: DSTS only lists capability flags.
const FAN_MODE:u32=0x00110019;
const FAN_CPU:u32=0x00110013;
const FAN_GPU:u32=0x00110014;
const CHARGE_LIMIT:u32=0x00120057;

fn decode_fan_mode(value:u32)->Result<u32,String>{
    let mode=value&0xff;
    if value&0x10000==0 || mode>2 {Err(format!("Unsupported fan mode status {value:#x}"))} else {Ok(mode)}
}
fn decode_rpm(value:u32)->Result<u32,String>{
    if value&0x10000==0 {Err(format!("Unsupported fan speed status {value:#x}"))} else {Ok((value&0xffff)*100)}
}
pub fn fan_mode()->Result<u32,String>{
    decode_fan_mode(Atk::open()?.io(0x22240c,&[0x53545344,8,FAN_MODE,0],64)?)
}
// CPU and GPU. The firmware reports 0, without the presence bit, for the GPU
// fan at times. That must not hide the CPU fan.
pub fn fan_rpm()->[Option<u32>;2]{
    let Ok(dev)=Atk::open() else {return [None;2];};
    [FAN_CPU,FAN_GPU].map(|id|{
        dev.io(0x22240c,&[0x53545344,8,id,0],64).and_then(decode_rpm).ok()
    })
}
pub fn set_fan_mode(mode:u32)->Result<(),String>{
    if mode>2 {return Err(format!("Invalid fan mode {mode}"));}
    let ack=Atk::open()?.io(0x22240c,&[0x53564544,8,FAN_MODE,mode],64)?;
    if ack!=1 {return Err(format!("Firmware rejected fan mode ({ack:#x})"));}
    let read=fan_mode()?;
    if read!=mode {return Err(format!("Expected fan mode {mode}, read {read}"));}
    Ok(())
}
pub fn set_battery_limit(percent:u32)->Result<(),String>{
    if !matches!(percent,60|80|100) {return Err(format!("Invalid charge limit {percent}"));}
    let ack=Atk::open()?.io(0x22240c,&[0x53564544,8,CHARGE_LIMIT,percent],64)?;
    if ack!=1 {return Err(format!("Firmware rejected charge limit ({ack:#x})"));}
    Ok(())
}

// SPI_GETTOUCHPADPARAMETERS returns capability and status flags in word 3.
// Windows ignores changes to the read-only touchpadEnabled flag. Use the
// Windows Precision Touchpad toggle chord, then wait for the user's status.
#[link(name="advapi32")]
extern "system" {
    fn RegGetValueW(key:isize, subkey:*const u16, value:*const u16, flags:u32,
        kind:*mut u32, data:*mut c_void, size:*mut u32)->i32;
}
#[link(name="user32")]
extern "system" {
    fn SendInput(count:u32, input:*const KeyInput, size:i32)->u32;
    fn GetAsyncKeyState(vkey:i32)->i16;
    fn GetShellWindow()->Handle;
}

// INPUT on Windows x64. The union reserves 32 bytes for MOUSEINPUT even
// though we only use the 24-byte KEYBDINPUT member.
#[repr(C)]
#[derive(Clone,Copy)]
struct KeyInput {
    kind:u32, alignment:u32, vk:u16, scan:u16, flags:u32,
    time:u32, reserved:u32, extra:usize, union_tail:u64,
}
const _: [();40]=[();std::mem::size_of::<KeyInput>()];

fn key(vk:u16, up:bool)->KeyInput {
    let flags=if vk==0x5b {1} else {0} | if up {2} else {0};
    KeyInput{kind:1,alignment:0,vk,scan:0,flags,time:0,reserved:0,extra:0,union_tail:0}
}

// Firmware keys are not window input, so Windows would refuse to focus the
// settings panel. An empty mouse event makes this the latest input process.
pub fn claim_input(){
    let empty=KeyInput{kind:0,alignment:0,vk:0,scan:0,flags:0,time:0,reserved:0,extra:0,union_tail:0};
    unsafe{SendInput(1,&empty,std::mem::size_of::<KeyInput>() as i32);}
}

fn pad_keys()->[KeyInput;6] {
    [key(0x11,false),key(0x5b,false),key(0x87,false),
     key(0x87,true),key(0x5b,true),key(0x11,true)]
}

fn user_pad_enabled()->Option<bool> {
    const HKCU:isize=0x80000001u32 as i32 as isize;
    let path=crate::wide(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status");
    let name=crate::wide("Enabled");
    let mut value=0u32;
    let mut size=4;
    let err=unsafe{RegGetValueW(HKCU,path.as_ptr(),name.as_ptr(),0x10,null_mut(),
        (&mut value as *mut u32).cast(),&mut size)};
    if err==0 && size==4 { Some(value!=0) } else { None }
}

fn read_pad()->Result<(bool,bool),String>{
    let mut p=[0u32;11];
    p[0]=1;
    if unsafe{SystemParametersInfoW(0xae,44,p.as_mut_ptr(),0)}==0 {return Err(error());}
    if p[0]!=1 || p[3]&1==0 {return Err("Precision Touchpad unavailable".into());}
    let enabled=user_pad_enabled().unwrap_or(p[3]&8!=0);
    // An attached external mouse may suppress input if the user opted out.
    let suppressed=p[3]&4!=0 && p[4]&1==0;
    Ok((enabled,suppressed))
}

pub fn held_keys()->&'static str{
    pick("release Ctrl, Alt, Shift and Win, then try again","ปล่อยปุ่ม Ctrl, Alt, Shift และ Win แล้วลองใหม่")
}
fn wait_modifiers()->Result<(),String>{
    // The fallback Ctrl+Alt+T must be released before Windows sees Ctrl+Win+F24.
    let start=std::time::Instant::now();
    while [0x10,0x11,0x12,0x5b,0x5c,0x87].iter().any(|&vk|unsafe{GetAsyncKeyState(vk)<0}){
        if start.elapsed()>=std::time::Duration::from_secs(2){
            return Err(held_keys().into());
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    Ok(())
}

fn send_pad_keys()->Result<(),String>{
    let keys=pad_keys();
    let size=std::mem::size_of::<KeyInput>() as i32;
    let sent=unsafe{SendInput(6,keys.as_ptr(),size)} as usize;
    if sent!=6 {
        let reason=error();
        if (1..6).contains(&sent) {
            // Complete key-up events for only the keys that went down.
            let held=sent.min(6-sent);
            unsafe{SendInput(held as u32,keys[6-held..].as_ptr(),size);}
        }
        return Err(format!("Windows accepted {sent}/6 touchpad key events: {reason}"));
    }
    Ok(())
}

pub fn pad(toggle:bool)->Result<String,String> {
    if toggle {wait_modifiers()?;}
    let mut state=read_pad()?;
    if toggle {
        let before=state.0;
        send_pad_keys()?;
        // Never blindly retry a toggle. The Windows shell updates asynchronously.
        let start=std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(30));
            state=read_pad()?;
            if state.0!=before {break;}
            if start.elapsed()>=std::time::Duration::from_millis(1500){
                return Err(format!("Ctrl+Win+F24 sent, Enabled still {}. Check Windows touchpad settings.",before as u8));
            }
        }
    }
    Ok(pad_text(state).into())
}
pub fn pad_text(state:(bool,bool))->&'static str{
    match state {
        (false,_)=>pick("Touchpad: off","ทัชแพด: ปิด"),
        (true,true)=>pick("Touchpad: on (paused while a mouse is connected)","ทัชแพด: เปิด (พักไว้ขณะต่อเมาส์)"),
        (true,false)=>pick("Touchpad: on","ทัชแพด: เปิด"),
    }
}

pub fn pad_enabled()->Result<bool,String>{read_pad().map(|(enabled,_)|enabled)}
pub fn set_pad(enabled:bool)->Result<(),String>{
    if pad_enabled()?!=enabled {pad(true)?;}
    Ok(())
}
// The Windows shell handles the touchpad chord. It loads after sign-in.
pub fn shell_ready()->bool{unsafe{!GetShellWindow().is_null()}}

#[cfg(test)]
mod pad_tests {
    use super::*;
    #[test]
    fn chord_layout() {
        let keys=pad_keys();
        assert_eq!(keys.map(|k|k.vk),[0x11,0x5b,0x87,0x87,0x5b,0x11]);
        assert_eq!(keys.map(|k|k.flags),[0,1,0,2,3,2]);
        assert_eq!(std::mem::offset_of!(KeyInput,vk),8);
        assert_eq!(std::mem::offset_of!(KeyInput,extra),24);
    }
    #[test]
    #[ignore="Changes the real touchpad, then restores its initial state"]
    fn pad_round_trip() {
        let saved=read_pad().unwrap().0;
        println!("Initial enabled={saved}, user={:?}",user_pad_enabled());
        let first=pad(true);
        std::thread::sleep(std::time::Duration::from_millis(350));
        let changed=read_pad().unwrap().0;
        println!("First {first:?}, enabled={changed}, user={:?}",user_pad_enabled());
        let restore=if saved!=changed {pad(true)} else {pad(false)};
        std::thread::sleep(std::time::Duration::from_millis(350));
        let restored=read_pad().unwrap().0;
        println!("Restore {restore:?}, enabled={restored}, user={:?}",user_pad_enabled());
        assert_eq!(saved,restored);
        assert_ne!(saved,changed);
        assert!(first.is_ok() && restore.is_ok());
    }
}

// Optional driver path if the WMI event class cannot be subscribed to.
struct Event(Handle);
impl Drop for Event { fn drop(&mut self) { unsafe {CloseHandle(self.0);} } }
pub fn listen(mut emit:impl FnMut(u32)) -> Result<(),String> {
    let event=Event(unsafe{CreateEventW(null_mut(),0,0,std::ptr::null())});
    if event.0.is_null(){return Err(error());}
    let dev=Atk::open()?;
    let h=event.0 as u64;
    dev.io(0x222400,&[h as u32,(h>>32) as u32],16)?;
    let _subscription=crate::service::Subscription::ready();
    println!("Listening on ATKACPI");
    loop {
        if unsafe{WaitForSingleObject(event.0,u32::MAX)}!=0 {return Err(error());}
        let code=dev.io(0x222408,&[],16)?;
        if code!=0 {emit(code);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn measured_fans(){
        for mode in 0..3 {assert_eq!(decode_fan_mode(0x02070000|mode),Ok(mode));}
        assert!(decode_fan_mode(0x02070003).is_err());
        assert!(decode_fan_mode(0).is_err());
        assert_eq!(decode_rpm(0x1002e),Ok(4600));
        assert!(decode_rpm(0).is_err());
        assert!(set_fan_mode(3).is_err());
        assert!(set_battery_limit(0).is_err());
    }
    #[test] fn measured_levels(){
        assert_eq!(decode_light(0x158000),Ok(0));
        assert_eq!(decode_light(0x158001),Ok(1));
        assert_eq!(decode_light(0x158003),Ok(3));
        assert!(decode_light(0x158004).is_err());
        assert!(decode_light(0).is_err());
    }
}

// The firmware needs this handshake before emitting hotkey events after a cold boot.
// Only the zero-argument INIT method. No persistent Fn-lock or power changes.
pub fn init() -> Result<u32,String> {
    Atk::open()?.io(0x22240c,&[0x54494e49,8,0,0],16)
}

#[cfg(test)]
mod live_tests {
    use super::*;
    #[test]
    #[ignore = "Changes the real fan mode, then restores its initial state"]
    fn fan_round_trip() {
        let saved=fan_mode().unwrap();
        let results=[1,2,0].map(set_fan_mode);
        let restored=set_fan_mode(saved);
        println!("initial {saved}, results {results:?}, restored {restored:?}");
        assert!(results.iter().all(Result::is_ok) && restored.is_ok());
        assert_eq!(fan_mode(),Ok(saved));
    }
    #[test]
    #[ignore = "Requires a K6500ZE with the keyboard not in use"]
    fn light_round_trip() {
        let dev=Atk::open().unwrap();
        let saved=dev.level().unwrap();
        let result=light(true);
        let read=dev.level();
        let restore=dev.io(0x22240c,&[0x53564544,8,0x50021,0x80|saved],64);
        std::thread::sleep(std::time::Duration::from_millis(120));
        let restored=dev.level();
        println!("initial {saved}, changed {read:?}, restored {restored:?}");
        assert_eq!(restore,Ok(1));
        assert_eq!(restored,Ok(saved));
        assert_eq!(read,Ok((saved+1)%4));
        assert!(result.is_ok());
    }
}


#[derive(Debug,Copy,Clone)]
pub enum Led {Mic,Camera}
impl Led {
    fn id(self)->u32 {match self {Self::Mic=>0x00040017,Self::Camera=>0x00060079}}
}
fn decode_indicator(value:u32)->Result<bool,String>{
    match value {
        0x10000=>Ok(false),0x10001=>Ok(true),
        _=>Err(format!("Unrecognized indicator value {value:#x}"))
    }
}
fn led_value(dev:&Atk,led:Led)->Result<bool,String>{
    decode_indicator(dev.io(0x22240c,&[0x53545344,8,led.id(),0],64)?)
}
pub fn led_status(led:Led)->Result<bool,String>{led_value(&Atk::open()?,led)}
pub fn sync_led(led:Led,on:bool)->Result<(),String>{
    let dev=Atk::open()?;
    if led_value(&dev,led)?==on {return Ok(());}
    let rc=dev.io(0x22240c,&[0x53564544,8,led.id(),on as u32],64)?;
    if rc!=1 {return Err(format!("Firmware response {rc:#x}"));}
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        if led_value(&dev,led)?==on {
            println!("{led:?} LED {}",if on{"ON"}else{"OFF"});
            return Ok(());
        }
    }
    Err("LED readback mismatch".into())
}

#[cfg(test)]
mod led_tests {
    use super::*;
    #[test] fn indicator_registers(){
        assert_eq!(Led::Mic.id(),0x40017);
        assert_eq!(Led::Camera.id(),0x60079);
        assert_eq!(decode_indicator(0x10000),Ok(false));
        assert_eq!(decode_indicator(0x10001),Ok(true));
        assert!(decode_indicator(0).is_err());
    }
}

// K6500ZE.303 _QD5 emits 0x4e. The EC handles the entire top row, including
// F1 sound mute. DSTS remained 0x10000 for both physically verified modes.
// Do not use DSTS alone as a live toggle state. At startup, apply only a mode
// that the user chose earlier (state.rs), never a default.
const FN_MODE:u32=0x00100023;

#[derive(Copy,Clone,Debug,PartialEq,Eq)]
pub enum Layer {Hotkeys,Function}
impl Layer {
    pub fn label(self)->&'static str {
        match self {
            Self::Hotkeys=>pick("Top row: hotkeys","แถวปุ่มบน: ปุ่มลัด"),
            Self::Function=>pick("Top row: F1–F12","แถวปุ่มบน: F1–F12"),
        }
    }
    fn opposite(self)->Self {
        match self {Self::Hotkeys=>Self::Function,Self::Function=>Self::Hotkeys}
    }
    fn command(self)->u32 {
        match self {Self::Hotkeys=>0,Self::Function=>1}
    }
}
fn firmware_hint(value:u32)->Result<Layer,String> {
    match value {
        0x10000=>Ok(Layer::Hotkeys),
        0x10001=>Ok(Layer::Function),
        _=>Err(format!("Unsupported Fn mode status {value:#x}"))
    }
}

#[link(name="kernel32")]
extern "system" {fn GetTickCount64()->u64;}

// A hint for the next Fn+Esc only. state.rs keeps the choice across restarts.
// Ignore last boot's file or malformed data. A wall-clock adjustment can
// invalidate the hint, but cannot change the hardware by itself.
fn boot_epoch()->u64 {
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_secs();
    now.saturating_sub(unsafe{GetTickCount64()}/1000)
}
fn session_file()->Option<std::path::PathBuf>{
    let dir=std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(dir).join("VivoFn").join("fn-session.txt"))
}
fn parse_session(s:&str,boot:u64,hint:Layer)->Option<Layer>{
    let mut fields=s.split_ascii_whitespace();
    let saved_boot=fields.next()?.parse::<u64>().ok()?;
    let saved_hint=fields.next()?.parse::<u32>().ok()?;
    let state=match fields.next()? {"0"=>Layer::Hotkeys,"1"=>Layer::Function,_=>return None};
    if saved_boot.abs_diff(boot)>5 || saved_hint!=hint.command() || fields.next().is_some(){
        return None;
    }
    Some(state)
}
fn session_mode(hint:Layer)->Option<Layer>{
    let text=std::fs::read_to_string(session_file()?).ok()?;
    parse_session(&text,boot_epoch(),hint)
}
fn remember_mode(hint:Layer,mode:Layer)->Result<(),String>{
    let path=session_file().ok_or("Missing local app folder")?;
    if let Some(dir)=path.parent(){std::fs::create_dir_all(dir).map_err(|e|e.to_string())?;}
    let data=format!("{} {} {}\n",boot_epoch(),hint.command(),mode.command());
    std::fs::write(path,data).map_err(|e|e.to_string())
}

fn send_layer(dev:&Atk,layer:Layer)->Result<(),String>{
    let ack=dev.io(0x22240c,&[0x53564544,8,FN_MODE,layer.command()],64)?;
    if ack!=1 {return Err(format!("Firmware rejected Fn mode ({ack:#x})"));}
    Ok(())
}
// For the service, which has no user session to remember the choice in.
pub fn set_layer(layer:Layer)->Result<(),String>{send_layer(&Atk::open()?,layer)}

#[derive(Default)]
pub struct FnMode {last:Option<(Layer,Layer)>}
impl FnMode {
    fn hint(dev:&Atk)->Result<Layer,String>{
        firmware_hint(dev.io(0x22240c,&[0x53545344,8,FN_MODE,0],64)?)
    }

    pub fn describe()->Result<String,String>{
        let hint=Self::hint(&Atk::open()?)?;
        Ok(match session_mode(hint) {
            Some(m)=>m.label().into(),
            None=>format!("{} {}",hint.label(),pick("(from the laptop)","(ค่าจากเครื่อง)")),
        })
    }

    pub fn select(&mut self,explicit:Option<Layer>)->Result<String,String>{
        let dev=Atk::open()?;
        let hint=Self::hint(&dev)?;
        let previous=session_mode(hint)
            .or_else(||self.last.filter(|(h,_)|*h==hint).map(|(_,mode)|mode))
            .unwrap_or(hint);
        let next=explicit.unwrap_or_else(||previous.opposite());
        send_layer(&dev,next)?;
        self.last=Some((hint,next));
        crate::state::save(crate::state::Key::Fn,next.command());
        if let Err(e)=remember_mode(hint,next) {
            eprintln!("Fn mode will be remembered only in this window: {e}");
        }
        Ok(next.label().into())
    }
}

#[cfg(test)]
mod fn_tests {
    use super::*;
    #[test] fn inverted_mode_verified_by_f1(){
        assert_eq!(Layer::Hotkeys.command(),0);
        assert_eq!(Layer::Function.command(),1);
        assert_eq!(firmware_hint(0x10000),Ok(Layer::Hotkeys));
        assert_eq!(firmware_hint(0x10001),Ok(Layer::Function));
        for invalid in [0,1,0x10002,u32::MAX] {assert!(firmware_hint(invalid).is_err());}
    }
    #[test] fn repeated_static_readback_does_not_break_toggle(){
        let h=firmware_hint(0x10000).unwrap();
        let first=h.opposite();
        let last=parse_session("10000 0 1",10001,h).unwrap();
        assert_eq!(first,last);
        assert_eq!(last.opposite(),Layer::Hotkeys);
        assert_eq!(parse_session("10000 0 0",10000,h).unwrap().opposite(),first);
    }
    #[test] fn ignore_changes_across_boot_or_bios(){
        for s in ["0 0 1","10000 1 0","10000 0 9","x","10000 0 1 x"] {
            assert_eq!(parse_session(s,10000,Layer::Hotkeys),None);
        }
    }
}
