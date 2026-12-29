// The short message after a hotkey, in the same style as the settings panel.
use crate::{panel,wide,Handle};
use std::{cell::{Cell,RefCell},io,ptr::null_mut};

#[link(name="user32")]
extern "system" {
    fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,
        x:i32,y:i32,w:i32,h:i32,parent:Handle,menu:Handle,instance:Handle,param:Handle)->Handle;
    fn DefWindowProcW(h:Handle,msg:u32,w:usize,l:isize)->isize;
    fn SetWindowPos(h:Handle,after:isize,x:i32,y:i32,w:i32,hh:i32,flags:u32)->i32;
    fn ShowWindow(h:Handle,cmd:i32)->i32;
    fn SetTimer(h:Handle,id:usize,ms:u32,proc:Handle)->usize;
    fn KillTimer(h:Handle,id:usize)->i32;
}

const HEIGHT:i32=48;
const PAD:i32=24;
const MARGIN:i32=64; // above the taskbar

thread_local! {
    static WINDOW:Cell<usize>=const {Cell::new(0)};
    static MESSAGE:RefCell<(String,bool)>=const {RefCell::new((String::new(),false))};
}

pub fn create()->Result<(),String>{
    unsafe {
        let name=panel::register("VivoFnMessage",window_proc)?;
        // Topmost, tool window, never activated: typing keeps its focus.
        let hwnd=CreateWindowExW(0x08000088,name.as_ptr(),wide("VivoFn").as_ptr(),0x80000000,
            0,0,0,0,null_mut(),null_mut(),null_mut(),null_mut());
        if hwnd.is_null() {return Err(io::Error::last_os_error().to_string());}
        panel::round_corners(hwnd);
        WINDOW.set(hwnd as usize);
    }
    Ok(())
}

pub fn show(text:&str,failed:bool){
    let hwnd=WINDOW.get() as Handle;
    if hwnd.is_null() {return;}
    MESSAGE.set((text.into(),failed));
    unsafe {
        let Some((work,dpi))=panel::place(hwnd) else {return;};
        let px=|n:i32|n*dpi as i32/96;
        let w=(panel::text_width(text,dpi)+2*px(PAD)).min(work.r-work.l);
        SetWindowPos(hwnd,-1,(work.l+work.r-w)/2,work.b-px(MARGIN+HEIGHT),w,px(HEIGHT),0x10);
        ShowWindow(hwnd,4); // SW_SHOWNOACTIVATE
        panel::redraw(hwnd);
        SetTimer(hwnd,1,1450,null_mut());
    }
}

unsafe extern "system" fn window_proc(hwnd:Handle,msg:u32,w:usize,l:isize)->isize{
    match msg {
        0x0f=>MESSAGE.with_borrow(|(text,failed)|panel::paint_message(hwnd,text,*failed)),
        0x14=>return 1,
        0x113=>{KillTimer(hwnd,1);ShowWindow(hwnd,0);}
        _=>return DefWindowProcW(hwnd,msg,w,l),
    }
    0
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore="Shows a real message for about 1.5 seconds"]
    fn message_hides_itself_and_never_takes_focus(){
        #[link(name="user32")]
        extern "system" {
            fn GetForegroundWindow()->Handle;
            fn IsWindowVisible(h:Handle)->i32;
            fn PeekMessageW(msg:*mut crate::Msg,h:Handle,min:u32,max:u32,remove:u32)->i32;
            fn DispatchMessageW(msg:*const crate::Msg)->isize;
        }
        create().unwrap();
        show("ไมค์: เปิด",false);
        let hwnd=WINDOW.get() as Handle;
        let start=std::time::Instant::now();
        let mut hidden=None;
        let mut focused=false;
        assert_ne!(unsafe{IsWindowVisible(hwnd)},0);
        while hidden.is_none() && start.elapsed().as_secs()<4 {
            unsafe {
                let mut msg=crate::Msg::default();
                while PeekMessageW(&mut msg,null_mut(),0,0,1)!=0 {DispatchMessageW(&msg);}
                focused|=GetForegroundWindow()==hwnd;
                if IsWindowVisible(hwnd)==0 {hidden=Some(start.elapsed().as_millis());}
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!focused);
        assert!(hidden.is_some_and(|ms|(1400..2000).contains(&ms)),"{hidden:?}");
    }
    #[test]
    #[ignore="Writes preview images beside the test executable"]
    fn preview(){
        for thai in [false,true] {
            crate::lang::set(thai);
            preview_language(if thai {"th"} else {"en"});
        }
    }
    fn preview_language(name:&str){
        use crate::{device,privacy,com,failure,Action};
        let messages=[
            Ok(device::Layer::Hotkeys.label().into()),Ok(device::Layer::Function.label().into()),
            Ok(device::pad_text((false,false)).into()),Ok(device::pad_text((true,true)).into()),
            Ok(device::light_text(0)),Ok(device::light_text(2)),
            Ok(com::mic_text(true).into()),Ok(privacy::camera_text(false)),
            Err(failure(Action::Camera,privacy::cancelled())),Err(failure(Action::Pad,device::held_keys())),
            Err(failure(Action::Light,"ATKACPI: Access is denied")),
        ];
        for (i,message) in messages.iter().enumerate() {
            let (text,failed)=match message {Ok(t)=>(t,false),Err(t)=>(t,true)};
            let (w,h)=(panel::text_width(text,144)+2*PAD*3/2,HEIGHT*3/2);
            unsafe{panel::save_message(&format!("osd-{name}-{i:02}.bmp"),w,h,144,text,failed);}
        }
    }
}
