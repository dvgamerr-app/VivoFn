#![cfg_attr(not(test), windows_subsystem = "windows")]
mod service;
mod upgrade;
mod com;
mod device;
mod lang;
mod osd;
mod panel;
mod privacy;
mod state;

use lang::pick;
use std::{ffi::c_void,io,ptr::null_mut,thread,time::{Duration,Instant}};

type Handle=*mut c_void;
#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd:usize, message:u32, wparam:usize, lparam:isize, time:u32, x:i32, y:i32, private:u32,
}
#[link(name="user32")]
extern "system" {
    fn MessageBoxW(h:Handle,text:*const u16,caption:*const u16,style:u32)->i32;
    fn RegisterHotKey(hwnd:Handle,id:i32,mods:u32,key:u32)->i32;
    fn PeekMessageW(msg:*mut Msg,h:Handle,min:u32,max:u32,remove:u32)->i32;
    fn GetMessageW(msg:*mut Msg,h:Handle,min:u32,max:u32)->i32;
    fn DispatchMessageW(msg:*const Msg)->isize;
    fn PostThreadMessageW(id:u32,msg:u32,w:usize,l:isize)->i32;
    fn SetTimer(hwnd:Handle,id:usize,ms:u32,proc:Handle)->usize;
}
#[link(name="kernel32")]
extern "system" {
    fn AttachConsole(pid:u32)->i32;
    fn GetCurrentThreadId()->u32;
    fn CreateMutexW(attrs:Handle,owner:i32,name:*const u16)->Handle;
    fn GetLastError()->u32;
}

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action {Pad,Light,Mic,Camera,Settings,FnLock}
use Action::*;
const SHORTCUTS:[(u8,Action);4]=[(b'T',Pad),(b'K',Light),(b'M',Mic),(b'S',Settings)];

fn state_key(action:Action)->Option<state::Key>{
    match action {
        Mic=>Some(state::Key::Mic),
        Pad=>Some(state::Key::Pad),
        Light=>Some(state::Key::Light),
        FnLock=>Some(state::Key::Fn),
        Camera|Settings=>None
    }
}
fn decode(code:u32)->Option<Action>{
    match code {
        0x4e=>Some(FnLock),
        0x6b=>Some(Pad),
        0xc7|0xc4=>Some(Light),
        0x7c=>Some(Mic),
        0x85=>Some(Camera),
        0x86|0x8b=>Some(Settings),
        _=>None
    }
}
fn perform(action:Action,modes:&mut device::FnMode)->Result<String,String>{
    match action {
        FnLock=>modes.select(None),
        Pad=>device::pad(true),
        Light=>device::light(true),
        Mic=>com::mic(true),
        Camera=>com::with_shell(privacy::toggle_camera),
        Settings=>panel::toggle().map(|()|String::new()),
    }
}

fn status(){
    for (name,item) in [("Fn Lock",device::FnMode::describe()),("Touchpad",device::pad(false)),("Light",device::light(false)),
                        ("Mic",com::mic(false)),("Camera",privacy::camera_disabled().map(privacy::camera_text))] {
        match item {
            Ok(info)=>println!("{info}"),
            Err(e)=>println!("{name}: {e}")
        }
    }
}

// Keep just the current diagnostic, without a history of key presses.
fn diagnostic_path()->Option<std::path::PathBuf>{
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("VivoFn").join("last-action.txt"))
}
fn diagnostic(message:&str){
    if let Some(path)=diagnostic_path(){
        if let Some(parent)=path.parent(){let _=std::fs::create_dir_all(parent);}
        let _=std::fs::write(path,message);
    }
}
fn last_result()->String{
    diagnostic_path().and_then(|path|std::fs::read_to_string(path).ok())
        .unwrap_or_default().chars().take(240).collect()
}
// Show only errors that the user can act on. The rest go to last-action.txt.
fn failure(action:Action,error:&str)->String{
    let name=match action {
        Pad=>pick("Touchpad","ทัชแพด"),
        Light=>pick("Keyboard light","ไฟคีย์บอร์ด"),
        Mic=>pick("Microphone","ไมค์"),
        Camera=>pick("Camera","กล้อง"),
        Settings=>pick("Settings panel","แผงตั้งค่า"),
        FnLock=>pick("Top row","แถวปุ่มบน"),
    };
    let clear=[device::held_keys(),privacy::cancelled()].contains(&error);
    format!("{name}: {}",if clear {error} else {pick("could not change","เปลี่ยนไม่สำเร็จ")})
}
fn show_result(a:Action, result:Result<String,String>, agent:bool) {
    let (label,detail)=match &result {
        Ok(text)=>(text.clone(),text.clone()),
        Err(e)=>(failure(a,e),format!("{a:?}: {e}")),
    };
    if agent {diagnostic(&detail);}
    println!("{detail}");
    osd::show(&label,result.is_err());
}

const EVENT:u32=0x8001;
const WM_HOTKEY:u32=0x0312;
const WM_TIMER:u32=0x0113;
fn init_keys() -> bool {
    match device::init() {
        Ok(1)=>{println!("ATK INIT confirmed (1)");return true;}
        Ok(v)=>println!("Unexpected ATK INIT reply {v:#x}"),
        Err(e)=>println!("ATK INIT: {e}"),
    }
    match com::init(){
        Ok(())=>true,
        Err(e)=>{println!("WMI INIT: {e}"); false}
    }
}
fn watch(tid:u32,agent:bool) {
    if agent {diagnostic("Waiting for a firmware hotkey");}
    if !init_keys() {
        println!("INIT not confirmed. Check the VivoFn service and ATKACPI driver.");
    }
    state::FIRMWARE_READY.store(true,std::sync::atomic::Ordering::Release);
    let emit=|id:u32| unsafe {
        if PostThreadMessageW(tid,EVENT,id as usize,0)==0 {println!("Fn event {id:#x}: {}",io::Error::last_os_error());}
    };
    loop {
        let wmi=com::listen(emit).err().unwrap_or_default();
        println!("WMI: {wmi}");
        let atk=device::listen(emit).err().unwrap_or_default();
        let error=format!("WMI: {wmi}. ATKACPI: {atk}. Retrying in 5 seconds.");
        if agent {diagnostic(&error);}
        println!("{error}");
        thread::sleep(Duration::from_secs(5));
    }
}


fn run(probe:bool,agent:bool)->Result<(),String>{
    let n=null_mut();
    let name=wide(r"Local\VivoFn-K6500ZE-v1");
    // The process owns this handle for its entire lifetime.
    let lock=unsafe{CreateMutexW(n,0,name.as_ptr())};
    let code=unsafe{GetLastError()};
    if lock.is_null(){return Err(io::Error::from_raw_os_error(code as i32).to_string());}
    if code==183{return Err("VivoFn is already running. Close its window first.".into());}
    let mut msg=Msg::default();
    unsafe{PeekMessageW(&mut msg,n,0,0,0);}
    let tid=unsafe{GetCurrentThreadId()};
    let mut last:Option<(Action,Instant)>=None;
    if probe {
        println!("Probe only. Press Fn keys. No actions will run.");
    } else {
        println!("Fn+Esc switches Hotkeys first / F1-F12 first. Hold Fn for the other layer.");
        println!("Hotkeys: F6 touchpad | F7 light | F9 mic | F10 camera | F12 VivoFn settings");
        for (i,(key,action)) in SHORTCUTS.iter().enumerate() {
            let ok=unsafe{RegisterHotKey(n,i as i32+1,0x4003,*key as u32)};
            let state=if ok==0 {"UNAVAILABLE"} else {"ready"};
            println!("Ctrl+Alt+{}  {action:?}  {state}",*key as char);
        }
    }
    println!("Minimize to keep running. Close this window to stop.");
    if !probe {
        if let Err(e)=osd::create() {println!("Hotkey messages: {e}");}
        if let Err(e)=panel::create(false) {println!("Settings panel: {e}");}
    }
    let mut modes=device::FnMode::default();
    let mut memory=state::Memory::load();
    let mut leds=privacy::Indicators::default();
    let mut camera_job:Option<thread::JoinHandle<Result<String,String>>>=None;
    let timer=if probe {0} else {
        let id=unsafe{SetTimer(n,0,750,n)};
        if id==0 {return Err("Cannot monitor privacy state".into());}
        leds.refresh(false,true);
        id
    };
    thread::spawn(move ||watch(tid,agent));
    if agent {
        // Let Windows Installer replace the executable when the service stops.
        thread::spawn(move ||{
            while service::running_pid().is_some() {
                thread::sleep(Duration::from_millis(500));
            }
            unsafe {PostThreadMessageW(tid,0x12,0,0);}
        });
    }
    loop {
        match unsafe{GetMessageW(&mut msg,n,0,0)} {
            -1=>return Err(io::Error::last_os_error().to_string()),
            0=>return Ok(()),
            _=>{}
        }
        if agent && !service::active() && msg.hwnd==0 {continue;}
        let action=match msg.message {
            EVENT if msg.hwnd==0=>{
                let code=msg.wparam as u32;
                let act=decode(code);
                println!("Fn event {code:#04x} -> {act:?}");
                act
            }
            WM_HOTKEY if msg.hwnd==0 && (1..=4).contains(&msg.wparam)=>{
                Some(SHORTCUTS[msg.wparam-1].1)
            }
            WM_TIMER if timer!=0 && msg.hwnd==0 && msg.wparam==timer=>{
                for error in memory.tick(&mut modes) {
                    println!("{error}");
                    if agent {diagnostic(&error);}
                }
                if camera_job.as_ref().is_some_and(|j|j.is_finished()){
                    let result=camera_job.take().unwrap().join()
                        .unwrap_or_else(|_|Err("Camera worker stopped".into()));
                    leds.refresh(false,true);
                    show_result(Camera,result,agent);
                    last=Some((Camera,Instant::now()));
                } else {
                    leds.refresh(camera_job.is_some(),false);
                }
                None
            }
            _=>{unsafe{DispatchMessageW(&msg);} None}
        };
        let Some(a)=action else {continue;};
        if probe {continue;}
        if let Some((prev,t))=last {
            let delay=if a==FnLock {500} else {250};
            if prev==a && t.elapsed()<Duration::from_millis(delay) {continue;}
        }
        last=Some((a,Instant::now()));
        if a==Camera {
            if camera_job.is_none(){
                camera_job=Some(thread::spawn(||com::with_shell(privacy::toggle_camera)));
            }
            continue;
        }
        let result=perform(a,&mut modes);
        if let (Some(key),true)=(state_key(a),result.is_ok()) {
            memory.pressed(key);
            state::remember(key);
        }
        if a==Settings && result.is_ok() {continue;} // the panel is its own feedback
        if a==Mic {leds.refresh(camera_job.is_some(),true);}
        show_result(a,result,agent);
    }
}

// The panel alone, for use without the hotkey agent. Exits when it is hidden.
fn panel_only()->Result<(),String>{
    panel::create(true)?;
    panel::toggle()?;
    let mut msg=Msg::default();
    while unsafe{GetMessageW(&mut msg,null_mut(),0,0)}>0 {unsafe{DispatchMessageW(&msg);}}
    Ok(())
}

fn main(){
    let mode=std::env::args().nth(1);
    if mode.as_deref()==Some("--after-service-stop"){
        if upgrade::after_stop().is_err(){std::process::exit(1);}
        return;
    }
    if mode.as_deref()==Some("--service"){
        if service::dispatch().is_err(){std::process::exit(1);}
        return;
    }
    lang::load();
    if mode.as_deref()==Some("--agent"){
        if run(false,true).is_err(){std::process::exit(1);}
        return;
    }
    if mode.as_deref()==Some("--panel"){
        if panel_only().is_err(){std::process::exit(1);}
        return;
    }
    if mode.as_deref()==Some("--check-link"){
        std::process::exit(if service::connected() && service::running_pid().is_some(){0}else{3});
    }
    if mode.as_deref()==Some("--info"){
        let service=match service::running_pid(){Some(id)=>format!("{} (PID {id})",pick("running","ทำงานอยู่")),None=>pick("stopped or unavailable","หยุดหรือไม่พร้อมใช้").into()};
        let link=if service::connected(){pick("connected","เชื่อมต่อแล้ว")}else{pick("not connected","ไม่ได้เชื่อมต่อ")};
        let mut lines=vec![format!("Service: {service}"),format!("{}: {link}",pick("Hotkeys","ตัวรับปุ่มลัด")),String::new()];
        for item in [device::FnMode::describe(),device::pad(false),device::light(false),com::mic(false),privacy::camera_disabled().map(privacy::camera_text)]{
            lines.push(item.unwrap_or_else(|e|e));
        }
        lines.push(format!("\n{}: {}",pick("Last action","ล่าสุด"),last_result()));
        lines.push(pick("\nFn+Esc   Switch between hotkeys and F1–F12\nF6   Touchpad\nF7   Keyboard light\nF9   Microphone\nF10   Camera\nF12   Settings panel",
            "\nFn+Esc   สลับปุ่มลัดกับ F1–F12\nF6   ทัชแพด\nF7   ไฟคีย์บอร์ด\nF9   ไมค์\nF10   กล้อง\nF12   แผงตั้งค่า").into());
        unsafe{MessageBoxW(null_mut(),wide(&lines.join("\n")).as_ptr(),wide(concat!("VivoFn ",env!("CARGO_PKG_VERSION"))).as_ptr(),0x40);}
        return;
    }
    unsafe{AttachConsole(u32::MAX);}
    println!("VivoFn {} | K6500ZE",env!("CARGO_PKG_VERSION"));
    status();
    if let Some(layer)=match mode.as_deref(){
        Some("--hotkeys-first")=>Some(device::Layer::Hotkeys),
        Some("--fkeys-first")=>Some(device::Layer::Function),
        _=>None,
    }{
        match device::FnMode::default().select(Some(layer)) {
            Ok(label)=>println!("{label}"),
            Err(e)=>{eprintln!("{e}");std::process::exit(2);}
        }
        return;
    }
    if mode.as_deref()==Some("--status"){
        println!("SCM PID: {:?}, agent link: {}",service::running_pid(),service::connected());
        println!("Last result: {}",last_result());
        for led in [device::Led::Mic,device::Led::Camera] {
            println!("{led:?} LED: {:?}",device::led_status(led));
        }
        return;
    }
    if mode.as_deref()==Some("--init") {
        if !init_keys(){std::process::exit(2);} return;
    }
    if let Err(e)=run(mode.as_deref()==Some("--probe"),false){
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn keys(){
        assert_eq!(decode(0x4e),Some(FnLock));
        assert_eq!(decode(0x6b),Some(Pad));
        assert_eq!(decode(0xc7),Some(Light));
        assert_eq!(decode(0xc4),Some(Light));
        assert_eq!(decode(0x7c),Some(Mic));
        assert_eq!(decode(0x85),Some(Camera));
        assert_eq!(decode(0x86),Some(Settings));
        assert_eq!(decode(0x8b),Some(Settings));
        for code in [0,0x10,0x20,0x6c,0x7b,0x82,0xff] {assert_eq!(decode(code),None);}
    }
    #[test] fn no_ordinary_function_keys_are_registered(){
        assert!(SHORTCUTS.iter().all(|(vk,_)| !(0x70..=0x7b).contains(vk)));
    }
    #[test] fn abi(){assert_eq!(std::mem::size_of::<Msg>(),48);}
}



#[cfg(test)]
mod transport_tests {
    use super::*;
    #[test]
    fn posted_fn_event_reaches_queue() {
        let mut msg=Msg::default();
        let tid=unsafe {
            PeekMessageW(&mut msg,null_mut(),0,0,0);
            GetCurrentThreadId()
        };
        thread::spawn(move|| {
            assert_ne!(unsafe {PostThreadMessageW(tid,EVENT,0x6b,0)},0);
        }).join().unwrap();
        assert_ne!(unsafe{PeekMessageW(&mut msg,null_mut(),EVENT,EVENT,1)},0);
        assert_eq!(msg.hwnd,0);
        assert_eq!(decode(msg.wparam as u32),Some(Pad));
    }
}
