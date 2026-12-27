// The SCM process owns only firmware initialization and the ACPI subscription.
// The user's process reads one-byte notifications. There is no incoming RPC.
use crate::{wide, Handle};
use std::{
    fs::File, io::{self, Read, Write},
    os::windows::io::{AsRawHandle,FromRawHandle},
    ptr::{null,null_mut}, sync::{atomic::{AtomicBool,Ordering},mpsc},
    thread, time::{Instant,Duration},
};

const NAME:&str="VivoFn";
const PIPE:&str=r"\\.\pipe\VivoFn.K6500ZE.events.v1";
static STOP:AtomicBool=AtomicBool::new(false);
static REINIT:AtomicBool=AtomicBool::new(false);

#[repr(C)]
struct Entry { name:*mut u16, main:Option<unsafe extern "system" fn(u32,*mut *mut u16)> }
#[repr(C)]
#[derive(Default)]
struct Status {kind:u32,state:u32,accepted:u32,error:u32,specific:u32,checkpoint:u32,hint:u32}

#[link(name="advapi32")]
extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text:*const u16,rev:u32,out:*mut Handle,size:*mut u32)->i32;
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
    fn LocalFree(ptr:Handle)->Handle;
    fn CreateFileW(path:*const u16,access:u32,share:u32,sa:Handle,creation:u32,flags:u32,template:Handle)->Handle;
    fn CreateNamedPipeW(name:*const u16,access:u32,mode:u32,instances:u32,out:u32,input:u32,timeout:u32,security:Handle)->Handle;
    fn ConnectNamedPipe(pipe:Handle,overlapped:Handle)->i32;
    fn DisconnectNamedPipe(pipe:Handle)->i32;
    fn GetNamedPipeClientSessionId(pipe:Handle,session:*mut u32)->i32;
    fn GetNamedPipeServerProcessId(pipe:Handle,process:*mut u32)->i32;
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

fn server_pipe(path:&str)->io::Result<File>{
    // One outbound instance. Reject remote clients and pre-existing pipe names.
    #[repr(C)]
    struct Security {size:u32,descriptor:Handle,inherit:i32}
    let mut attrs=Security{size:std::mem::size_of::<Security>() as u32,descriptor:null_mut(),inherit:0};
    let acl=wide("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;IU)");
    if unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(acl.as_ptr(),1,&mut attrs.descriptor,null_mut())}==0{
        return Err(io::Error::last_os_error());
    }
    let h=unsafe{CreateNamedPipeW(wide(path).as_ptr(),1|0x80000,1|8,1,512,0,500,(&mut attrs as *mut Security).cast())};
    let error=io::Error::last_os_error();
    unsafe {LocalFree(attrs.descriptor);}
    if h as isize == -1 {return Err(error);}
    Ok(unsafe{File::from_raw_handle(h)})
}

fn connect(pipe:Handle)->bool {
    let rc=unsafe{ConnectNamedPipe(pipe,null_mut())};
    if rc!=0 {return false;} // nonblocking pipe just entered listening mode
    match io::Error::last_os_error().raw_os_error() {
        Some(535)=>true, // client already connected
        Some(232)=>{unsafe{DisconnectNamedPipe(pipe);}false}
        _=>false
    }
}

fn serve(h:Handle)->io::Result<()>{
    let mut pipe=server_pipe(PIPE)?;
    let handle=pipe.as_raw_handle();
    let (tx,rx)=mpsc::sync_channel::<(Instant,u8)>(16);
    report(h,4,0);
    thread::spawn(move||{
        let send=|code:u32|{
            if crate::decode(code).is_some() {
                let _=tx.try_send((Instant::now(),code as u8));
            }
        };
        loop {
            crate::init_keys();
            let _=crate::com::listen(send);
            let _=crate::device::listen(send);
            thread::sleep(Duration::from_secs(5));
        }
    });
    let mut ready=false;
    let mut heartbeat=Instant::now();
    while !STOP.load(Ordering::Acquire) {
        if REINIT.swap(false,Ordering::AcqRel){thread::spawn(crate::init_keys);}
        if !ready {ready=connect(handle);}
        let code=match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((t,c)) if t.elapsed()<Duration::from_millis(800)=>c,
            Err(mpsc::RecvTimeoutError::Disconnected)=>return Err(io::Error::from_raw_os_error(1067)),
            _ if heartbeat.elapsed()>=Duration::from_secs(2)=>0,
            _=>continue
        };
        if !ready {continue;}
        let mut id=u32::MAX;
        let local=unsafe{GetNamedPipeClientSessionId(handle,&mut id)!=0 && id!=u32::MAX &&
            id==WTSGetActiveConsoleSessionId()};
        if !local || pipe.write(&[code]).ok()!=Some(1) {
            unsafe{DisconnectNamedPipe(handle);}
            ready=false;
        }
        heartbeat=Instant::now();
    }
    if ready {let _=pipe.write(&[255]);}
    Ok(())
}

// The client accepts input only from the live process registered with SCM.
pub fn running_pid()->Option<u32>{
    unsafe {
        let manager=OpenSCManagerW(null(),null(),1);
        if manager.is_null(){return None;}
        let svc=OpenServiceW(manager,wide(NAME).as_ptr(),4);
        CloseServiceHandle(manager);
        if svc.is_null(){return None;}
        let mut s=[0u32;9];
        let mut used=0;
        let ok=QueryServiceStatusEx(svc,0,s.as_mut_ptr(),36,&mut used);
        CloseServiceHandle(svc);
        (ok!=0 && s[1]==4 && s[7]!=0).then_some(s[7])
    }
}

fn client_pipe(path:&str)->io::Result<File>{
    // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION
    let h=unsafe{CreateFileW(wide(path).as_ptr(),0x80000000,0,null_mut(),3,0x110000,null_mut())};
    if h as isize == -1 {return Err(io::Error::last_os_error());}
    Ok(unsafe{File::from_raw_handle(h)})
}

const LINK:&str=r"Local\VivoFn.K6500ZE.Connected";
pub fn connected()->bool{
    let h=unsafe{OpenEventW(0x100000,0,wide(LINK).as_ptr())};
    if h.is_null(){return false;}
    unsafe{CloseHandle(h);}
    true
}

pub fn listen(emit:impl Fn(u32)) {
    loop {
        if active() {
            if let Ok(mut pipe)=client_pipe(PIPE) {
                let mut pid=0;
                let ok=unsafe{GetNamedPipeServerProcessId(pipe.as_raw_handle(),&mut pid)};
                if ok!=0 && pid!=0 && running_pid()==Some(pid) {
                    let event=unsafe{CreateEventW(null_mut(),1,1,wide(LINK).as_ptr())};
                    let mut data=[0u8];
                    while pipe.read_exact(&mut data).is_ok() {
                        let code=data[0] as u32;
                        if code==255 {unsafe{CloseHandle(event);} return;}
                        if !active() {break;}
                        if crate::decode(code).is_some(){emit(code);}
                    }
                    if !event.is_null(){unsafe{CloseHandle(event);}}
                }
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn service_struct_layout(){
        assert_eq!(std::mem::size_of::<Status>(),28);
        assert_eq!(std::mem::size_of::<Entry>(),16);
    }
    #[test]fn pipe_round_trip(){
        let path=format!(r"\\.\pipe\VivoFn.Test.{}",std::process::id());
        let mut server=server_pipe(&path).unwrap();
        let h=server.as_raw_handle();
        assert!(server_pipe(&path).is_err());
        assert!(!connect(h));
        let mut client=client_pipe(&path).unwrap();
        assert!(connect(h));
        let mut pid=0;
        assert_ne!(unsafe{GetNamedPipeServerProcessId(client.as_raw_handle(),&mut pid)},0);
        assert_eq!(pid,std::process::id());
        server.write_all(&[0x6b]).unwrap();
        let mut v=[0];
        client.read_exact(&mut v).unwrap();
        assert_eq!(crate::decode(v[0] as u32),Some(crate::Pad));
    }
}
