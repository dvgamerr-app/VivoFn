// The settings panel: Fn+F12 shows or hides it. Two rows of three buttons,
// each applied and saved with one click. Keys with their own hotkey stay out.
use crate::{device,lang::{self,pick},state::{self,Key},wide,Handle};
use std::{cell::{Cell,RefCell},io,ptr::{null,null_mut}};

#[repr(C)]
#[derive(Default,Clone,Copy)]
pub struct Rect {pub l:i32,pub t:i32,pub r:i32,pub b:i32}
#[repr(C)]
struct Class {
    style:u32,proc:unsafe extern "system" fn(Handle,u32,usize,isize)->isize,extra:[i32;2],
    instance:Handle,icon:Handle,cursor:Handle,brush:Handle,menu:*const u16,name:*const u16,
}
#[repr(C)]
#[derive(Default)]
struct Monitor {size:u32,full:Rect,work:Rect,flags:u32}
#[repr(C)]
struct Paint {dc:Handle,erase:i32,area:Rect,restore:i32,update:i32,reserved:[u8;32]}
#[repr(C)]
struct Bitmap {
    size:u32,w:i32,h:i32,planes:u16,bits:u16,compression:u32,bytes:u32,
    ppm:[i32;2],used:u32,important:u32,palette:u32,
}
#[repr(C)]
struct Track {size:u32,flags:u32,hwnd:Handle,hover:u32}
#[repr(C)]
#[derive(Default)]
struct Power {ac:u8,flag:u8,percent:u8,saver:u8,life:u32,full:u32}

#[link(name="user32")]
extern "system" {
    fn RegisterClassW(class:*const Class)->u16;
    fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,
        x:i32,y:i32,w:i32,h:i32,parent:Handle,menu:Handle,instance:Handle,param:Handle)->Handle;
    fn DefWindowProcW(h:Handle,msg:u32,w:usize,l:isize)->isize;
    fn SetThreadDpiAwarenessContext(context:isize)->isize;
    fn GetDpiForWindow(h:Handle)->u32;
    fn GetForegroundWindow()->Handle;
    fn SetForegroundWindow(h:Handle)->i32;
    fn MonitorFromWindow(h:Handle,flags:u32)->Handle;
    fn GetMonitorInfoW(monitor:Handle,info:*mut Monitor)->i32;
    fn SetWindowPos(h:Handle,after:isize,x:i32,y:i32,w:i32,hh:i32,flags:u32)->i32;
    fn ShowWindow(h:Handle,cmd:i32)->i32;
    fn IsWindowVisible(h:Handle)->i32;
    fn GetClientRect(h:Handle,r:*mut Rect)->i32;
    fn InvalidateRect(h:Handle,r:*const Rect,erase:i32)->i32;
    fn BeginPaint(h:Handle,p:*mut Paint)->Handle;
    fn EndPaint(h:Handle,p:*const Paint)->i32;
    fn DrawTextW(dc:Handle,text:*const u16,len:i32,r:*mut Rect,format:u32)->i32;
    fn SetTimer(h:Handle,id:usize,ms:u32,proc:Handle)->usize;
    fn KillTimer(h:Handle,id:usize)->i32;
    fn TrackMouseEvent(track:*mut Track)->i32;
    fn LoadCursorW(instance:Handle,name:usize)->Handle;
    fn PostQuitMessage(code:i32);
}
#[link(name="gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc:Handle)->Handle;
    fn CreateDIBSection(dc:Handle,info:*const Bitmap,usage:u32,bits:*mut *mut u32,section:Handle,offset:u32)->Handle;
    fn SelectObject(dc:Handle,object:Handle)->Handle;
    fn DeleteObject(object:Handle)->i32;
    fn DeleteDC(dc:Handle)->i32;
    fn BitBlt(dc:Handle,x:i32,y:i32,w:i32,h:i32,from:Handle,sx:i32,sy:i32,op:u32)->i32;
    fn CreateFontW(h:i32,w:i32,esc:i32,angle:i32,weight:i32,italic:u32,under:u32,strike:u32,
        charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->Handle;
    fn SetBkMode(dc:Handle,mode:i32)->i32;
    fn SetTextColor(dc:Handle,color:u32)->u32;
}
#[link(name="kernel32")]
extern "system" {
    fn GetSystemPowerStatus(power:*mut Power)->i32;
    fn LoadLibraryExW(name:*const u16,file:Handle,flags:u32)->Handle;
    fn GetProcAddress(dll:Handle,name:*const std::ffi::c_char)->Handle;
}

// Device-independent pixels, scaled by the monitor's DPI.
const WIDTH:i32=380;
const HEIGHT:i32=246;
const PAD:i32=20;
const BAR:i32=44;
type Text=(&'static str,&'static str); // English, Thai
const ROWS:[(i32,Text,[(u32,Text);3]);2]=[
    (16,("Fan","พัดลม"),[(1,("Quiet","เงียบ")),(0,("Normal","ปกติ")),(2,("Boost","แรง"))]),
    (112,("Charge limit","ชาร์จแบตไม่เกิน"),[(60,("60%","60%")),(80,("80%","80%")),(100,("100%","100%"))]),
];
const FAN:usize=0;
const BATTERY:usize=1;
// A small switch in the bottom right corner. Always shown in both languages.
const LANGUAGE:usize=2;
const LANGUAGES:[&str;2]=["EN","ไทย"];
const FOOT:Rect=Rect{l:WIDTH-PAD-104,t:200,r:WIDTH-PAD,b:230};

fn options(row:usize)->usize {if row==LANGUAGE {2} else {3}}
fn bar(row:usize)->Rect{
    if row==LANGUAGE {return FOOT;}
    let top=ROWS[row].0+30;
    Rect{l:PAD,t:top,r:WIDTH-PAD,b:top+BAR}
}

const BACK:u32=0x202020;
const TRACK:u32=0x2e2e2e;
const HOVER:u32=0x3d3d3d;
const CHOSEN:u32=0x565656;
const ACCENT:u32=0x4cc2ff;
const TEXT:u32=0xffffff;
const MUTED:u32=0xb4b4b4;
const WARN:u32=0xff99a4;

#[derive(Default)]
struct View {
    hwnd:Cell<usize>, quit:Cell<bool>,
    chosen:[Cell<Option<u32>>;2], // None: firmware does not say, or no choice yet
    hover:Cell<Option<(usize,usize)>>,
    row:Cell<usize>, keyboard:Cell<bool>,
    rpm:Cell<[Option<u32>;2]>,
    error:RefCell<Option<String>>,
}
thread_local! {static VIEW:View=View::default();}

pub fn create(quit_on_hide:bool)->Result<(),String>{
    unsafe {
        let name=register("VivoFnPanel",window_proc)?;
        // WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP
        let hwnd=CreateWindowExW(0x88,name.as_ptr(),wide("VivoFn").as_ptr(),0x80000000,
            0,0,WIDTH,HEIGHT,null_mut(),null_mut(),null_mut(),null_mut());
        if hwnd.is_null() {return Err(io::Error::last_os_error().to_string());}
        round_corners(hwnd);
        VIEW.with(|v|{v.hwnd.set(hwnd as usize);v.quit.set(quit_on_hide);});
    }
    Ok(())
}

type Proc=unsafe extern "system" fn(Handle,u32,usize,isize)->isize;
pub unsafe fn register(name:&str,proc:Proc)->Result<Vec<u16>,String>{
    // Windows that this thread creates from now on are DPI aware.
    SetThreadDpiAwarenessContext(-4);
    let name=wide(name);
    let class=Class{style:0,proc,extra:[0;2],instance:null_mut(),icon:null_mut(),
        cursor:LoadCursorW(null_mut(),32512),brush:null_mut(),menu:null(),name:name.as_ptr()};
    if RegisterClassW(&class)==0 {return Err(io::Error::last_os_error().to_string());}
    Ok(name)
}
// Moves the window to the monitor in use. Returns its work area and DPI.
pub unsafe fn place(hwnd:Handle)->Option<(Rect,u32)>{
    let mut m=Monitor{size:std::mem::size_of::<Monitor>() as u32,..Default::default()};
    if GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(),1),&mut m)==0 {return None;}
    // Move first: the DPI belongs to the monitor that the window is on.
    SetWindowPos(hwnd,-1,m.work.l,m.work.t,0,0,0x11);
    Some((m.work,GetDpiForWindow(hwnd)))
}
pub unsafe fn redraw(hwnd:Handle){InvalidateRect(hwnd,null(),0);}

pub unsafe fn round_corners(hwnd:Handle){
    let dll=LoadLibraryExW(wide("dwmapi.dll").as_ptr(),null_mut(),0x800);
    if dll.is_null() {return;}
    let set=GetProcAddress(dll,c"DwmSetWindowAttribute".as_ptr());
    if set.is_null() {return;}
    let set:unsafe extern "system" fn(Handle,u32,*const u32,u32)->i32=std::mem::transmute(set);
    set(hwnd,33,&2,4); // DWMWA_WINDOW_CORNER_PREFERENCE = ROUND
    set(hwnd,34,&0x484848,4); // DWMWA_BORDER_COLOR
}

pub fn toggle()->Result<(),String>{
    VIEW.with(|v|{
        let hwnd=v.hwnd.get() as Handle;
        if hwnd.is_null() {return Err("Settings panel unavailable".into());}
        if unsafe{IsWindowVisible(hwnd)}!=0 {hide(v);} else {show(v)?;}
        Ok(())
    })
}

fn show(v:&View)->Result<(),String>{
    let hwnd=v.hwnd.get() as Handle;
    *v.error.borrow_mut()=None;
    v.hover.set(None);
    v.keyboard.set(false);
    v.row.set(FAN);
    v.chosen[BATTERY].set(state::load(Key::Battery));
    refresh(v);
    unsafe {
        let (work,dpi)=place(hwnd).ok_or_else(||io::Error::last_os_error().to_string())?;
        let px=|n:i32|n*dpi as i32/96;
        let (w,h,gap)=(px(WIDTH),px(HEIGHT),px(12));
        SetWindowPos(hwnd,-1,work.r-w-gap,work.b-h-gap,w,h,0x10);
        ShowWindow(hwnd,5);
        device::claim_input();
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd,null(),0);
        SetTimer(hwnd,1,1500,null_mut());
    }
    Ok(())
}
fn hide(v:&View){
    let hwnd=v.hwnd.get() as Handle;
    unsafe {
        if IsWindowVisible(hwnd)==0 {return;}
        KillTimer(hwnd,1);
        ShowWindow(hwnd,0);
        if v.quit.get() {PostQuitMessage(0);}
    }
}

fn refresh(v:&View){
    v.rpm.set(device::fan_rpm());
    match device::fan_mode() {
        Ok(mode)=>v.chosen[FAN].set(Some(mode)),
        Err(e)=>{v.chosen[FAN].set(None);*v.error.borrow_mut()=Some(format!("{}: {e}",pick("Fan unavailable","อ่านพัดลมไม่ได้")));}
    }
}

fn choose(v:&View,row:usize,option:usize){
    if row==LANGUAGE {
        lang::set(option==1);
        *v.error.borrow_mut()=state::try_save(Key::Language,option as u32).err().map(not_saved);
        return;
    }
    let value=ROWS[row].2[option].0;
    let (key,result)=if row==FAN {(Key::Fan,device::set_fan_mode(value))}
        else {(Key::Battery,device::set_battery_limit(value))};
    *v.error.borrow_mut()=match result {
        Ok(())=>{
            v.chosen[row].set(Some(value));
            state::try_save(key,value).err().map(not_saved)
        }
        Err(e)=>{println!("{key:?}: {e}");Some(format!("{}: {e}",pick("Could not change","ปรับไม่ได้")))}
    };
}

fn not_saved(e:io::Error)->String{
    format!("{}: {e}",pick("Applied but not saved","ปรับแล้ว แต่จำค่าไม่ได้"))
}

fn selected(v:&View,row:usize)->Option<usize>{
    if row==LANGUAGE {return Some(lang::thai() as usize);}
    let value=v.chosen[row].get()?;
    ROWS[row].2.iter().position(|(option,_)|*option==value)
}
fn step(current:Option<usize>,right:bool,count:usize)->usize{
    match current {None=>1,Some(i)=>if right {(i+1).min(count-1)} else {i.saturating_sub(1)}}
}

// Position in device-independent pixels -> (row, option).
fn hit(x:i32,y:i32)->Option<(usize,usize)>{
    (0..=LANGUAGE).find_map(|row|{
        let b=bar(row);
        ((b.l..b.r).contains(&x) && (b.t..b.b).contains(&y))
            .then(||(row,((x-b.l)*options(row) as i32/(b.r-b.l)) as usize))
    })
}

unsafe extern "system" fn window_proc(hwnd:Handle,msg:u32,w:usize,l:isize)->isize{
    VIEW.with(|v|{
        let point=||{
            let dpi=GetDpiForWindow(hwnd).max(96) as i32;
            hit(l as i16 as i32*96/dpi,(l>>16) as i16 as i32*96/dpi)
        };
        let redraw=||{InvalidateRect(hwnd,null(),0);};
        match msg {
            0x0f=>paint(v,hwnd),
            0x14=>return 1,
            0x06 if w&0xffff==0=>hide(v), // clicked elsewhere
            0x10=>hide(v),
            0x113=>{refresh(v);redraw();}
            0x200=>{
                let over=point();
                if v.hover.replace(over)!=over {redraw();}
                let mut track=Track{size:std::mem::size_of::<Track>() as u32,flags:2,hwnd,hover:0};
                TrackMouseEvent(&mut track);
            }
            0x2a3=>{v.hover.set(None);redraw();}
            0x201=>if let Some((row,option))=point() {
                v.keyboard.set(false);
                v.row.set(row);
                choose(v,row,option);
                redraw();
            },
            0x100=>{
                match w {
                    0x1b=>{hide(v);return 0;}
                    0x26=>v.row.set(v.row.get().saturating_sub(1)),
                    0x28=>v.row.set((v.row.get()+1).min(LANGUAGE)),
                    0x09=>v.row.set((v.row.get()+1)%(LANGUAGE+1)),
                    0x25|0x27=>{
                        let row=v.row.get();
                        let now=selected(v,row);
                        let next=step(now,w==0x27,options(row));
                        if now!=Some(next) {choose(v,row,next);}
                    }
                    _=>return 0,
                }
                v.keyboard.set(true);
                redraw();
            }
            0x218=>{
                if w==18 {state::resumed();} // PBT_APMRESUMEAUTOMATIC
                return 1;
            }
            _=>return DefWindowProcW(hwnd,msg,w,l),
        }
        0
    })
}

fn mix(under:u32,over:u32,amount:f32)->u32{
    [0,8,16].iter().fold(0,|out,&shift|{
        let (a,b)=((under>>shift&255) as f32,(over>>shift&255) as f32);
        out|((a+(b-a)*amount).round() as u32)<<shift
    })
}
// An anti-aliased rounded rectangle. GDI's own RoundRect has jagged corners.
fn fill(pixels:&mut [u32],stride:i32,r:Rect,radius:f32,color:u32){
    let (cx,cy)=((r.l+r.r) as f32/2.0,(r.t+r.b) as f32/2.0);
    let (hw,hh)=((r.r-r.l) as f32/2.0-radius,(r.b-r.t) as f32/2.0-radius);
    let rows=pixels.len() as i32/stride.max(1);
    for y in r.t.max(0)..r.b.min(rows) {
        for x in r.l.max(0)..r.r.min(stride) {
            let dx=((x as f32+0.5-cx).abs()-hw).max(0.0);
            let dy=((y as f32+0.5-cy).abs()-hh).max(0.0);
            let cover=(radius-dx.hypot(dy)+0.5).clamp(0.0,1.0);
            let p=&mut pixels[(y*stride+x) as usize];
            *p=mix(*p,color,cover);
        }
    }
}

fn thousands(n:u32)->String{
    if n<1000 {n.to_string()} else {format!("{},{:03}",n/1000,n%1000)}
}
fn speeds(rpm:[Option<u32>;2])->String{
    let [cpu,gpu]=rpm.map(|n|n.map_or("–".into(),thousands));
    format!("CPU {cpu}  ·  GPU {gpu} RPM")
}
fn battery_percent()->Option<u8>{
    let mut power=Power::default();
    (unsafe{GetSystemPowerStatus(&mut power)}!=0 && power.percent<=100).then_some(power.percent)
}
fn hint(battery:Option<u32>)->&'static str{
    match battery {
        Some(60)=>pick("Best if always plugged in","ถนอมแบตที่สุด เหมาะกับเสียบสายตลอด"),
        Some(80)=>pick("Good if often plugged in","สมดุล เหมาะกับเสียบสายบ่อย"),
        Some(_)=>pick("Full charge for use on the go","ชาร์จเต็ม เหมาะกับใช้นอกบ้าน"),
        None=>pick("Not set. Try 80%","ยังไม่ได้เลือก แนะนำ 80%"),
    }
}

unsafe fn paint(v:&View,hwnd:Handle){
    let dpi=GetDpiForWindow(hwnd);
    paint_window(hwnd,|pixels,w,dc|{draw_shapes(v,pixels,w,dpi);draw_text(v,dc,dpi);});
}
pub unsafe fn paint_message(hwnd:Handle,text:&str,failed:bool){
    let dpi=GetDpiForWindow(hwnd);
    paint_window(hwnd,|pixels,w,dc|draw_message(pixels,w,dc,dpi,text,failed));
}
unsafe fn draw_message(pixels:&mut [u32],w:i32,dc:Handle,dpi:u32,text:&str,failed:bool){
    pixels.fill(BACK);
    let font=font(16,700,dpi);
    let original=SelectObject(dc,font);
    SetBkMode(dc,1);
    SetTextColor(dc,colorref(if failed {WARN} else {TEXT}));
    let mut area=Rect{l:0,t:0,r:w,b:pixels.len() as i32/w.max(1)};
    DrawTextW(dc,wide(text).as_ptr(),-1,&mut area,0x8825); // as in draw_text, centered
    SelectObject(dc,original);
    DeleteObject(font);
}
pub fn text_width(text:&str,dpi:u32)->i32{
    unsafe {
        let dc=CreateCompatibleDC(null_mut());
        let font=font(16,700,dpi);
        let original=SelectObject(dc,font);
        let mut area=Rect::default();
        DrawTextW(dc,wide(text).as_ptr(),-1,&mut area,0xc20); // CALCRECT, SINGLELINE, NOPREFIX
        SelectObject(dc,original);
        DeleteObject(font);
        DeleteDC(dc);
        area.r
    }
}
unsafe fn font(size:i32,weight:i32,dpi:u32)->Handle{
    CreateFontW(-size*dpi as i32/96,0,0,0,weight,0,0,0,1,0,0,5,0,wide("Leelawadee UI").as_ptr())
}
fn colorref(rgb:u32)->u32 {(rgb&0xff)<<16|rgb&0xff00|rgb>>16} // COLORREF is BGR

unsafe fn paint_window(hwnd:Handle,draw:impl FnOnce(&mut [u32],i32,Handle)){
    let mut p:Paint=std::mem::zeroed();
    let screen=BeginPaint(hwnd,&mut p);
    let mut client=Rect::default();
    GetClientRect(hwnd,&mut client);
    let (w,h)=(client.r,client.b);
    render(screen,w,h,draw,|dc,_|{BitBlt(screen,0,0,w,h,dc,0,0,0xcc0020);});
    EndPaint(hwnd,&p);
}
unsafe fn render(screen:Handle,w:i32,h:i32,draw:impl FnOnce(&mut [u32],i32,Handle),done:impl FnOnce(Handle,*const u32)){
    let info=Bitmap{size:40,w,h:-h,planes:1,bits:32,compression:0,bytes:0,ppm:[0;2],used:0,important:0,palette:0};
    let dc=CreateCompatibleDC(screen);
    let mut bits=null_mut();
    let bitmap=CreateDIBSection(dc,&info,0,&mut bits,null_mut(),0);
    if !bitmap.is_null() && !bits.is_null() {
        let previous=SelectObject(dc,bitmap);
        // GDI writes text to the same memory, always after the shapes.
        draw(std::slice::from_raw_parts_mut(bits,(w*h) as usize),w,dc);
        done(dc,bits);
        SelectObject(dc,previous);
        DeleteObject(bitmap);
    }
    DeleteDC(dc);
}

fn button(row:usize,option:usize,inset:i32)->Rect{
    let b=bar(row);
    let edge=|i:usize|b.l+(b.r-b.l)*i as i32/options(row) as i32;
    Rect{l:edge(option)+inset,t:b.t+inset,r:edge(option+1)-inset,b:b.b-inset}
}
fn scale(r:Rect,dpi:u32)->Rect{
    let px=|n:i32|n*dpi as i32/96;
    Rect{l:px(r.l),t:px(r.t),r:px(r.r),b:px(r.b)}
}

fn draw_shapes(v:&View,pixels:&mut [u32],stride:i32,dpi:u32){
    let radius=|n:f32|n*dpi as f32/96.0;
    pixels.fill(BACK);
    for row in 0..=LANGUAGE {
        fill(pixels,stride,scale(bar(row),dpi),radius(10.0),TRACK);
        let active=selected(v,row);
        for option in 0..options(row) {
            if active==Some(option) {
                if row==LANGUAGE && !(v.keyboard.get() && v.row.get()==row) {
                    // Quieter than the two main settings.
                    fill(pixels,stride,scale(button(row,option,3),dpi),radius(7.0),CHOSEN);
                    continue;
                }
                if v.keyboard.get() && v.row.get()==row {
                    fill(pixels,stride,scale(button(row,option,0),dpi),radius(10.0),TEXT);
                    fill(pixels,stride,scale(button(row,option,2),dpi),radius(8.0),BACK);
                }
                fill(pixels,stride,scale(button(row,option,4),dpi),radius(7.0),ACCENT);
            } else if v.hover.get()==Some((row,option)) {
                fill(pixels,stride,scale(button(row,option,4),dpi),radius(7.0),HOVER);
            }
        }
    }
}

unsafe fn draw_text(v:&View,dc:Handle,dpi:u32){
    let (bold,normal)=(font(16,700,dpi),font(14,400,dpi));
    let original=SelectObject(dc,bold);
    SetBkMode(dc,1);
    let write=|text:&str,area:Rect,align:u32,font:Handle,color:u32|{
        SelectObject(dc,font);
        SetTextColor(dc,colorref(color));
        let mut r=scale(area,dpi);
        // VCENTER | SINGLELINE | NOPREFIX | END_ELLIPSIS
        DrawTextW(dc,wide(text).as_ptr(),-1,&mut r,align|0x8824);
    };
    for (row,(top,title,options)) in ROWS.iter().enumerate() {
        let line=Rect{l:PAD,t:*top,r:WIDTH-PAD,b:top+26};
        write(pick(title.0,title.1),line,0,bold,TEXT);
        let detail=if row==FAN {
            Some(speeds(v.rpm.get()))
        } else {battery_percent().map(|n|format!("{} {n}%",pick("Now","ตอนนี้")))};
        write(&detail.unwrap_or_default(),line,2,normal,MUTED);
        let active=selected(v,row);
        for (i,(_,label)) in options.iter().enumerate() {
            let on=active==Some(i);
            write(pick(label.0,label.1),button(row,i,0),1,if on {bold} else {normal},if on {0} else {TEXT});
        }
    }
    for (i,label) in LANGUAGES.iter().enumerate() {
        let on=selected(v,LANGUAGE)==Some(i);
        let focused=on && v.keyboard.get() && v.row.get()==LANGUAGE;
        write(label,button(LANGUAGE,i,0),1,normal,if focused {0} else if on {TEXT} else {MUTED});
    }
    let line=Rect{l:PAD,t:FOOT.t,r:FOOT.l-10,b:FOOT.b};
    match &*v.error.borrow() {
        Some(e)=>write(e,line,0,normal,WARN),
        None=>write(hint(v.chosen[BATTERY].get()),line,0,normal,MUTED),
    }
    SelectObject(dc,original);
    DeleteObject(bold);
    DeleteObject(normal);
}

#[cfg(test)]
unsafe fn save(name:&str,w:i32,h:i32,draw:impl FnOnce(&mut [u32],i32,Handle)){
    render(null_mut(),w,h,draw,|_,bits|{
        let size=(w*h*4) as u32;
        let mut file=b"BM".to_vec();
        for n in [54+size,0,54,40,w as u32,-h as u32,1|32<<16,0,size,0,0,0,0] {file.extend(n.to_le_bytes());}
        file.extend(std::slice::from_raw_parts(bits.cast::<u8>(),size as usize));
        std::fs::write(std::env::current_exe().unwrap().with_file_name(name),file).unwrap();
    });
}
#[cfg(test)]
pub unsafe fn save_message(name:&str,w:i32,h:i32,dpi:u32,text:&str,failed:bool){
    save(name,w,h,|pixels,w,dc|draw_message(pixels,w,dc,dpi,text,failed));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn abi(){
        assert_eq!(std::mem::size_of::<Class>(),72);
        assert_eq!(std::mem::size_of::<Paint>(),72);
        assert_eq!(std::mem::size_of::<Monitor>(),40);
        assert_eq!(std::mem::size_of::<Track>(),24);
        assert_eq!(std::mem::size_of::<Power>(),12);
    }
    #[test] fn clicks_match_the_drawn_buttons(){
        for row in 0..=LANGUAGE {
            for option in 0..options(row) {
                let b=button(row,option,1);
                for (x,y) in [(b.l,b.t),(b.r-1,b.b-1),((b.l+b.r)/2,(b.t+b.b)/2)] {
                    assert_eq!(hit(x,y),Some((row,option)));
                }
            }
        }
        for (x,y) in [(0,60),(PAD-1,60),(WIDTH-PAD,60),(100,20),(100,100),(100,HEIGHT-1),(-5,-5)] {
            assert_eq!(hit(x,y),None);
        }
    }
    #[test] fn every_button_is_a_value_the_firmware_accepts(){
        for (value,_) in ROWS[FAN].2 {assert!(Key::Fan.valid(value));}
        for (value,_) in ROWS[BATTERY].2 {assert!(Key::Battery.valid(value));}
    }
    #[test] fn arrows_stop_at_the_ends(){
        assert_eq!(step(None,true,3),1);
        assert_eq!(step(None,false,3),1);
        assert_eq!(step(Some(0),false,3),0);
        assert_eq!(step(Some(1),true,3),2);
        assert_eq!(step(Some(2),true,3),2);
        assert_eq!(step(Some(1),true,2),1);
    }
    #[test]
    #[ignore="Changes the real fan mode and leaves the charge limit at 100%"]
    fn hidden_panel_applies_clicks_and_keys(){
        #[link(name="user32")]
        extern "system" {fn SendMessageW(h:Handle,msg:u32,w:usize,l:isize)->isize;}
        // config.toml and the images land beside the test executable.
        let original=device::fan_mode().unwrap();
        create(false).unwrap();
        VIEW.with(|v|unsafe{
            let hwnd=v.hwnd.get() as Handle;
            let dpi=GetDpiForWindow(hwnd) as i32;
            let click=|x:i32,y:i32|{SendMessageW(hwnd,0x201,1,((y*dpi/96)<<16|(x*dpi/96)) as isize);};
            let key=|code:usize|{SendMessageW(hwnd,0x100,code,0);};
            let shot=|name:&str|{
                save(name,WIDTH*dpi/96,HEIGHT*dpi/96,|pixels,w,dc|{
                    draw_shapes(v,pixels,w,dpi as u32);
                    draw_text(v,dc,dpi as u32);
                });
            };
            refresh(v);
            shot("1-open.bmp");
            click(320,68);
            click(190,164);
            let clicked=(device::fan_mode(),state::load(Key::Fan),state::load(Key::Battery));
            v.hover.set(Some((FAN,0)));
            refresh(v);
            shot("2-clicked.bmp");
            v.hover.set(None);
            for code in [0x25,0x26,0x25] {key(code);} // left, up, left
            let keyed=(device::fan_mode(),state::load(Key::Fan),state::load(Key::Battery));
            shot("3-keys.bmp");
            *v.error.borrow_mut()=Some("ATKACPI: Access is denied".into());
            shot("4-error.bmp");
            *v.error.borrow_mut()=None;
            assert!(!lang::thai());
            click(335,215);
            assert_eq!((lang::thai(),state::load(Key::Language)),(true,Some(1)));
            shot("5-thai.bmp");
            for code in [0x28,0x28,0x28] {key(code);} // down to the language switch
            shot("6-language-keys.bmp");
            key(0x25);
            assert_eq!((lang::thai(),state::load(Key::Language)),(false,Some(0)));
            let restored=(device::set_fan_mode(original),device::set_battery_limit(100));
            assert_eq!(clicked,(Ok(2),Some(2),Some(80)));
            assert_eq!(keyed,(Ok(0),Some(0),Some(60)));
            assert_eq!(restored,(Ok(()),Ok(())));
        });
    }
    #[test] fn blending(){
        assert_eq!(mix(0x202020,0x4cc2ff,1.0),0x4cc2ff);
        assert_eq!(mix(0x202020,0x4cc2ff,0.0),0x202020);
        assert_eq!(thousands(4600),"4,600");
        assert_eq!(thousands(0),"0");
        assert_eq!(speeds([Some(4600),None]),"CPU 4,600  ·  GPU – RPM");
    }
}
