use crate::{com,device::{self,Led},lang::pick,wide,Handle};
use std::{io,thread,time::{Duration,Instant}};

// K6500ZE. Only ever address the integrated Sonix video function. Never use
// a class-wide command, a wildcard or a USB parent (which may include audio).
const PREFIX:&str=r"USB\VID_3277&PID_0010&MI_00\";
fn matches_camera(id:&str)->bool{
    id.to_ascii_uppercase().starts_with(PREFIX) && id.len()>PREFIX.len()
        && id[PREFIX.len()..].bytes().all(|b|b.is_ascii_alphanumeric() || b==b'&' || b==b'_' || b==b'-')
}
fn camera_id()->Result<&'static str,String>{
    static CAMERA:std::sync::OnceLock<String>=std::sync::OnceLock::new();
    if let Some(id)=CAMERA.get(){return Ok(id);}
    type List=unsafe extern "system" fn(*const u16,*mut u16,u32,u32)->u32;
    api()?;
    let dll=unsafe{GetModuleHandleW(wide("cfgmgr32.dll").as_ptr())};
    if dll.is_null(){return Err("Device manager not loaded".into());}
    let addr=unsafe{GetProcAddress(dll,c"CM_Get_Device_ID_ListW".as_ptr())};
    if addr.is_null(){return Err("Device enumeration unavailable".into());}
    let list:List=unsafe{std::mem::transmute(addr)};
    let mut buf=vec![0u16;32768];
    let class=wide("{ca3e7ab9-b4c3-4ae6-8251-579ef933890f}");
    let rc=unsafe{list(class.as_ptr(),buf.as_mut_ptr(),buf.len() as u32,0x300)};
    if rc!=0{return Err(format!("Camera enumeration failed ({rc:#x})"));}
    let mut ids=buf.split(|c|*c==0).take_while(|s|!s.is_empty()).map(String::from_utf16_lossy)
        .filter(|id|matches_camera(id));
    let id=ids.next().ok_or("No supported integrated camera")?;
    if ids.next().is_some(){return Err("Ambiguous integrated camera".into());}
    Ok(CAMERA.get_or_init(||id))
}

const DISABLED:u32=22;
const DN_STARTED:u32=0x8;
const DN_HAS_PROBLEM:u32=0x400;

type Locate=unsafe extern "system" fn(*mut u32,*mut u16,u32)->u32;
type Status=unsafe extern "system" fn(*mut u32,*mut u32,u32,u32)->u32;
// Rust's minimal Windows GNU toolchain omits the cfgmgr32 import library.
// Keep the Windows system module loaded for the lifetime of the process.
fn api()->Result<(Locate,Status),String>{
    static API:std::sync::OnceLock<Result<(Locate,Status),String>>=std::sync::OnceLock::new();
    API.get_or_init(||unsafe{
        let dll=LoadLibraryExW(wide("cfgmgr32.dll").as_ptr(),std::ptr::null_mut(),0x800);
        if dll.is_null(){return Err(io::Error::last_os_error().to_string());}
        let locate=GetProcAddress(dll,c"CM_Locate_DevNodeW".as_ptr());
        let status=GetProcAddress(dll,c"CM_Get_DevNode_Status".as_ptr());
        if locate.is_null() || status.is_null(){return Err("Missing device status API".into());}
        Ok((std::mem::transmute::<Handle,Locate>(locate),std::mem::transmute::<Handle,Status>(status)))
    }).clone()
}

#[repr(C)]
struct ShellInfo {
    cb:u32,mask:u32,window:Handle,verb:*const u16,file:*const u16,
    params:*const u16,dir:*const u16,show:i32,instance:Handle,id_list:Handle,
    class:*const u16,key:Handle,hotkey:u32,icon:Handle,process:Handle
}
#[link(name="shell32")]
extern "system" { fn ShellExecuteExW(info:*mut ShellInfo)->i32; }
#[link(name="kernel32")]
extern "system" {
    fn GetModuleHandleW(name:*const u16)->Handle;
    fn LoadLibraryExW(name:*const u16,file:Handle,flags:u32)->Handle;
    fn GetProcAddress(dll:Handle,name:*const std::ffi::c_char)->Handle;
    fn GetSystemDirectoryW(buf:*mut u16,size:u32)->u32;
    fn WaitForSingleObject(h:Handle,timeout:u32)->u32;
    fn GetExitCodeProcess(h:Handle,code:*mut u32)->i32;
    fn CloseHandle(h:Handle)->i32;
}

fn disabled(flags:u32,problem:u32)->Result<bool,String> {
    match (flags&DN_STARTED!=0,flags&DN_HAS_PROBLEM!=0,problem) {
        (true,false,0)=>Ok(false),
        (false,true,DISABLED)=>Ok(true),
        _=>Err(format!("Camera state uncertain (flags {flags:#x}, problem {problem})"))
    }
}

pub fn camera_disabled()->Result<bool,String>{
    let mut id=wide(camera_id()?);
    let (mut dev,mut flags,mut problem)=(0,0,0);
    let (locate,status)=api()?;
    let rc=unsafe{locate(&mut dev,id.as_mut_ptr(),0)};
    if rc!=0{return Err(format!("Built-in camera not found ({rc:#x})"));}
    let rc=unsafe{status(&mut flags,&mut problem,dev,0)};
    if rc!=0{return Err(format!("Camera status unavailable ({rc:#x})"));}
    disabled(flags,problem)
}

fn camera_args(turn_off:bool,id:&str)->String {
    let op=if turn_off{"/disable-device"}else{"/enable-device"};
    format!(r#"{op} "{id}""#)
}

// Use only Windows' own pnputil, only in response to Fn+F10. The resident
// hotkey process needs no extra privileges. No preview or capture session.
fn switch_camera(turn_off:bool)->Result<u32,String>{
    let mut directory=[0u16;512];
    let len=unsafe{GetSystemDirectoryW(directory.as_mut_ptr(),directory.len() as u32)} as usize;
    if len==0 || len>=directory.len(){return Err("Cannot locate Windows system folder".into());}
    let mut file=directory[..len].to_vec();
    file.extend(wide(r"\pnputil.exe"));
    let args=wide(&camera_args(turn_off,camera_id()?));
    let verb=wide("runas");
    let mut info:ShellInfo=unsafe{std::mem::zeroed()};
    info.cb=std::mem::size_of::<ShellInfo>() as u32;
    // SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI
    info.mask=0x40|0x100|0x400;
    info.verb=verb.as_ptr();
    info.file=file.as_ptr();
    info.params=args.as_ptr();
    info.dir=directory.as_ptr();
    info.show=0;
    if unsafe{ShellExecuteExW(&mut info)}==0 {
        let e=io::Error::last_os_error();
        return Err(if e.raw_os_error()==Some(1223){cancelled().into()}else{e.to_string()});
    }
    if info.process.is_null(){return Err("Windows returned no camera process handle".into());}
    let mut code=0;
    let done=unsafe{WaitForSingleObject(info.process,30000)==0 &&
        GetExitCodeProcess(info.process,&mut code)!=0};
    unsafe{CloseHandle(info.process);}
    if !done{return Err("Camera change pending. Check Device Manager.".into());}
    Ok(code)
}

pub fn cancelled()->&'static str {pick("cancelled","ยกเลิกแล้ว")}
pub fn camera_text(off:bool)->String{
    if off {pick("Camera: off","กล้อง: ปิด")}else{pick("Camera: on","กล้อง: เปิด")}.into()
}

pub fn toggle_camera()->Result<String,String>{
    let want_off=!camera_disabled()?;
    // Never illuminate a privacy indicator just because an action was requested.
    if !want_off {device::sync_led(Led::Camera,false)?;}
    println!("Fn+F10: requesting {} of integrated Sonix camera",if want_off{"disable"}else{"enable"});
    let rc=switch_camera(want_off)?;
    let deadline=Instant::now()+Duration::from_secs(5);
    loop {
        if camera_disabled()==Ok(want_off) {
            return Ok(camera_text(want_off));
        }
        if Instant::now()>=deadline {
            return Err(format!("Camera change not confirmed (pnputil exit {rc}). Check Device Manager."));
        }
        thread::sleep(Duration::from_millis(120));
    }
}

// Refresh status after hotkeys and when Windows changes the default mic or
// device status. Read the LEDs again occasionally to recover after sleep.
#[derive(Default)]
pub struct Indicators {
    mic:Option<bool>, camera:Option<bool>, last_check:Option<Instant>,
    last_problem:Option<String>,
}
impl Indicators {
    pub fn refresh(&mut self,camera_busy:bool,force:bool) {
        let verify=force || self.last_check.is_none_or(|t|t.elapsed()>=Duration::from_secs(30));
        let mut errors=Vec::new();
        let mut sync=|led:Led, state:Result<bool,String>, cache:&mut Option<bool>|{
            let on=state.unwrap_or_else(|e|{errors.push(e);false});
            if verify || *cache!=Some(on){
                match device::sync_led(led,on) {
                    Ok(())=>*cache=Some(on),
                    Err(e)=>{*cache=None;errors.push(format!("{led:?} LED: {e}"));}
                }
            }
        };
        sync(Led::Mic,com::mic_state(false),&mut self.mic);
        if !camera_busy {sync(Led::Camera,camera_disabled(),&mut self.camera);}
        if verify {self.last_check=Some(Instant::now());}
        let problem=(!errors.is_empty()).then(||errors.join(" | "));
        if problem!=self.last_problem {
            if let Some(ref e)=problem {println!("Indicator warning: {e}");}
            else {println!("Indicators synchronized");}
            self.last_problem=problem;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn camera_status_requires_confirmation(){
        assert_eq!(disabled(0x180600a,0),Ok(false));
        assert_eq!(disabled(DN_HAS_PROBLEM,22),Ok(true));
        assert!(disabled(0,0).is_err());
        assert!(disabled(DN_HAS_PROBLEM,10).is_err());
        assert!(disabled(DN_STARTED|DN_HAS_PROBLEM,22).is_err());
    }
    #[test] fn only_the_integrated_device(){
        assert_eq!(std::mem::size_of::<ShellInfo>(),112);
        let id=format!("{PREFIX}TEST&0001");
        assert!(matches_camera(&id));
        assert_eq!(camera_args(true,&id),format!("/disable-device \"{id}\""));
        assert_eq!(camera_args(false,&id),format!("/enable-device \"{id}\""));
        assert!(!matches_camera("USB\\OTHER"));
        assert!(!matches_camera(&format!("{PREFIX}*")));
        assert!(!matches_camera(&format!("{PREFIX}A\" /force")));
    }
}
