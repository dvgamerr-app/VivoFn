// MSI runs this after StopServices and before uninstalling the previous MSI.
// 0.6.1 can leave its agent blocked indefinitely when the pipe never connected.
use crate::{service,Handle};
use std::{io,ptr::null_mut,thread,time::{Instant,Duration}};

#[repr(C)]
struct Process {
    size:u32, usage:u32, pid:u32, heap:usize, module:u32, threads:u32, parent:u32,
    priority:i32, flags:u32, name:[u16;260],
}
#[link(name="kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->Handle;
    fn Process32FirstW(snapshot:Handle,process:*mut Process)->i32;
    fn Process32NextW(snapshot:Handle,process:*mut Process)->i32;
}
#[link(name="shell32")]
extern "system" {
    fn SHGetFolderPathW(owner:Handle,id:i32,token:Handle,flags:u32,path:*mut u16)->i32;
}
#[link(name="kernel32")]
extern "system" {
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
    fn QueryFullProcessImageNameW(process:Handle,flags:u32,path:*mut u16,size:*mut u32)->i32;
    fn WaitForSingleObject(process:Handle,ms:u32)->u32;
    fn TerminateProcess(process:Handle,exit:u32)->i32;
    fn CloseHandle(process:Handle)->i32;
}
struct Owned(Handle);
impl Drop for Owned {fn drop(&mut self){unsafe{CloseHandle(self.0);}}}

fn installed_image()->io::Result<String>{
    let mut path=[0u16;260];
    if unsafe{SHGetFolderPathW(null_mut(),0x26,null_mut(),0,path.as_mut_ptr())}!=0 {
        return Err(io::Error::other("Cannot locate Program Files"));
    }
    let n=path.iter().position(|c|*c==0).unwrap_or(0);
    if n<3 {return Err(io::Error::other("Invalid Program Files path"));}
    Ok(format!(r"{}\VivoFn\VivoFn.exe",String::from_utf16_lossy(&path[..n])))
}
fn desktop_image(session:u32,path:&str,expected:&str)->bool{
    session!=0 && session!=u32::MAX && path.eq_ignore_ascii_case(expected)
}
fn candidates()->io::Result<Vec<u32>>{
    let mut result=Vec::new();
    unsafe{
        let snap=CreateToolhelp32Snapshot(2,0);
        if snap as isize == -1 {return Err(io::Error::last_os_error());}
        let snapshot=Owned(snap);
        let mut p:Process=std::mem::zeroed();
        p.size=std::mem::size_of::<Process>() as u32;
        if Process32FirstW(snapshot.0,&mut p)==0 {return Err(io::Error::last_os_error());}
        loop {
            let n=p.name.iter().position(|c|*c==0).unwrap_or(p.name.len());
            if String::from_utf16_lossy(&p.name[..n]).eq_ignore_ascii_case("VivoFn.exe")
                && service::session(p.pid)!=0 {
                result.push(p.pid);
            }
            if Process32NextW(snapshot.0,&mut p)==0 {break;}
        }
    }
    Ok(result)
}

pub fn after_stop()->io::Result<()>{
    let start=Instant::now();
    while !service::stopped()? {
        if start.elapsed()>Duration::from_secs(10){return Err(io::Error::other("Service still running"));}
        thread::sleep(Duration::from_millis(100));
    }
    let expected=installed_image()?;
    for pid in candidates()? {
        // Check identity on the same open handle used for waiting and cleanup.
        let h=unsafe{OpenProcess(0x100000|0x1000|1,0,pid)};
        if h.is_null(){continue;}
        let process=Owned(h);
        let mut path=[0u16;1024];
        let mut n=path.len() as u32;
        if unsafe{QueryFullProcessImageNameW(process.0,0,path.as_mut_ptr(),&mut n)}==0 {continue;}
        let image=String::from_utf16_lossy(&path[..n as usize]);
        if !desktop_image(service::session(pid),&image,&expected){continue;}
        if unsafe{WaitForSingleObject(process.0,2000)}==258 && service::stopped()? {
            // The old desktop listener has no documents or unsaved user data.
            unsafe{TerminateProcess(process.0,0);}
            if unsafe{WaitForSingleObject(process.0,3000)}!=0 {
                return Err(io::Error::other("Old VivoFn listener still running"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn cleanup_only_targets_installed_agent(){
        assert_eq!(std::mem::size_of::<Process>(),568);
        candidates().unwrap();
        let path=installed_image().unwrap();
        assert!(desktop_image(1,&path.to_lowercase(),&path));
        assert!(!desktop_image(0,&path,&path));
        assert!(!desktop_image(u32::MAX,&path,&path));
        assert!(!desktop_image(1,r"C:\Temp\VivoFn.exe",&path));
        assert!(!desktop_image(1,&format!("{path}.bak"),&path));
    }
}
