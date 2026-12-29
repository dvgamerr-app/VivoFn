// Device initialization runs in the service. The desktop subscribes to the
// firmware directly, so input never has to cross the session boundary.
use crate::{wide, Handle};
use std::{
    io, ptr::{null,null_mut}, sync::atomic::{AtomicBool,Ordering},
    thread, time::{Instant,Duration},
};

const NAME:&str="VivoFn";
static STOP:AtomicBool=AtomicBool::new(false);
static REINIT:AtomicBool=AtomicBool::new(false);

#[repr(C)]
struct Entry { name:*mut u16, main:Option<unsafe extern "system" fn(u32,*mut *mut u16)> }
#[repr(C)]
#[derive(Default)]
struct Status {kind:u32,state:u32,accepted:u32,error:u32,specific:u32,checkpoint:u32,hint:u32}

#[link(name="advapi32")]
extern "system" {
    fn StartServiceCtrlDispatcherW(table:*const Entry)->i32;
    fn RegisterServiceCtrlHandlerExW(name:*const u16,callback:unsafe extern "system" fn(u32,u32,Handle,Handle)->u32,ctx:Handle)->Handle;
    fn SetServiceStatus(handle:Handle,status:*const Status)->i32;
    fn OpenSCManagerW(host:*const u16,db:*const u16,access:u32)->Handle;
    fn OpenServiceW(manager:Handle,name:*const u16,access:u32)->Handle;
    fn QueryServiceStatusEx(service:Handle,level:u32,buf:*mut u32,len:u32,used:*mut u32)->i32;
    fn CloseServiceHandle(handle:Handle)->i32;
}
#[link(name="kernel32")]
extern "system" {
    fn CreateEventW(attrs:Handle,manual:i32,init:i32,name:*const u16)->Handle;
    fn OpenEventW(access:u32,inherit:i32,name:*const u16)->Handle;
    fn CloseHandle(h:Handle)->i32;
    fn WTSGetActiveConsoleSessionId()->u32;
    fn GetCurrentProcessId()->u32;
    fn ProcessIdToSessionId(pid:u32,session:*mut u32)->i32;
}

pub fn active()->bool {
    let mut id=u32::MAX;
    unsafe {ProcessIdToSessionId(GetCurrentProcessId(),&mut id)!=0 &&
        id!=u32::MAX && id==WTSGetActiveConsoleSessionId()}
}

pub fn dispatch()->io::Result<()>{
    let mut name=wide(NAME);
    let table=[Entry{name:name.as_mut_ptr(),main:Some(start)},Entry{name:null_mut(),main:None}];
    if unsafe{StartServiceCtrlDispatcherW(table.as_ptr())}==0 {return Err(io::Error::last_os_error());}
    Ok(())
}

unsafe extern "system" fn control(op:u32,event:u32,_data:Handle,_ctx:Handle)->u32{
    match op {
        1|5=>STOP.store(true,Ordering::Release), // stop / shutdown
        4=>(), // interrogate
        13 if matches!(event,7|18)=>REINIT.store(true,Ordering::Release), // resume
        13=>(),
        _=>return 120,
    }
    0
}

fn report(h:Handle,state:u32,err:u32){
    let mut s=Status{kind:0x10,state,error:err,..Default::default()};
    match state {
        2|3=>{s.checkpoint=1;s.hint=5000;}
        4=>s.accepted=1|4|0x40,
        _=>()
    }
    unsafe{SetServiceStatus(h,&s);}
}

unsafe extern "system" fn start(_:u32,_:*mut *mut u16){
    let h=RegisterServiceCtrlHandlerExW(wide(NAME).as_ptr(),control,null_mut());
    if h.is_null(){return;}
    report(h,2,0);
    let result=std::panic::catch_unwind(||serve(h));
    report(h,3,0);
    let error=match result{
        Ok(Ok(()))=>0,
        Ok(Err(e))=>e.raw_os_error().unwrap_or(31) as u32,
        Err(_)=>1064
    };
    report(h,1,error);
}

fn serve(h:Handle)->io::Result<()>{
    crate::state::create_config();
    // A delayed driver at boot should not leave the keyboard disabled.
    // Keep the SCM thread responsive even if the WMI provider stalls.
    thread::Builder::new().name("firmware-init".into()).spawn(||{
        // Load config.toml here too: the desktop agent starts only after
        // sign-in, and Windows delays it further.
        let mut retry=Some(Instant::now());
        let mut ready=false;
        let mut tries=0;
        while !STOP.load(Ordering::Acquire) {
            if REINIT.swap(false,Ordering::AcqRel) {
                retry=Some(Instant::now());
                ready=false;
                tries=0;
            }
            if retry.is_some_and(|at|Instant::now()>=at) {
                ready=ready || crate::init_keys();
                let done=ready && crate::state::restore_firmware().is_ok();
                tries+=1;
                // Every 2 seconds for the first minute. After that, only
                // INIT is worth waiting for.
                retry=match (done,tries<30) {
                    (true,_)=>None,
                    (false,true)=>Some(Instant::now()+Duration::from_secs(2)),
                    (false,false)=>(!ready).then(||Instant::now()+Duration::from_secs(10)),
                };
            }
            thread::sleep(Duration::from_millis(500));
        }
    })?;
    report(h,4,0);
    while !STOP.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

pub fn session(pid:u32)->u32{
    let mut id=u32::MAX;
    if unsafe{ProcessIdToSessionId(pid,&mut id)}==0 {u32::MAX}else{id}
}

fn query()->io::Result<(u32,u32)>{
    unsafe {
        let manager=OpenSCManagerW(null(),null(),1);
        if manager.is_null(){return Err(io::Error::last_os_error());}
        let svc=OpenServiceW(manager,wide(NAME).as_ptr(),4);
        let error=io::Error::last_os_error();
        CloseServiceHandle(manager);
        if svc.is_null(){return Err(error);}
        let mut s=[0u32;9];
        let mut used=0;
        let ok=QueryServiceStatusEx(svc,0,s.as_mut_ptr(),36,&mut used);
        let error=io::Error::last_os_error();
        CloseServiceHandle(svc);
        if ok==0 {return Err(error);}
        Ok((s[1],s[7]))
    }
}
pub fn stopped()->io::Result<bool>{
    match query(){
        Ok((state,_))=>Ok(state==1),
        Err(e) if e.raw_os_error()==Some(1060)=>Ok(true),
        Err(e)=>Err(e),
    }
}
pub fn running_pid()->Option<u32>{
    let (state,pid)=query().ok()?;
    (state==4 && pid!=0).then_some(pid)
}

// Existence of the session-local event indicates an open WMI or ATK
// subscription, not just a running process. Drop it before reconnecting.
#[cfg(test)]
const LINK:&str=r"Local\VivoFn.K6500ZE.Listener.test";
#[cfg(not(test))]
const LINK:&str=r"Local\VivoFn.K6500ZE.Listener.v2";
pub struct Subscription(Handle);
impl Subscription {
    pub fn ready()->Self {
        Self(unsafe{CreateEventW(null_mut(),1,1,wide(LINK).as_ptr())})
    }
}
impl Drop for Subscription{
    fn drop(&mut self){
        if !self.0.is_null(){unsafe{CloseHandle(self.0);}}
    }
}
pub fn connected()->bool{
    let h=unsafe{OpenEventW(0x100000,0,wide(LINK).as_ptr())};
    if h.is_null(){return false;}
    unsafe{CloseHandle(h);}
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn service_struct_layout(){
        assert_eq!(std::mem::size_of::<Status>(),28);
        assert_eq!(std::mem::size_of::<Entry>(),16);
    }

    #[test]fn listener_marker_follows_subscription(){
        assert!(!connected());
        let subscription=Subscription::ready();
        assert!(connected());
        drop(subscription);
        assert!(!connected());
    }
}
