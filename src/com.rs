use crate::lang::pick;
use std::{ffi::c_void,ptr::null_mut};
type P = *mut c_void;
type Hr = i32;
type ResultOf<T> = Result<T,String>;

#[repr(C)]
struct Guid(u32,u16,u16,[u8;8]);
const LOCATOR:Guid=Guid(0x4590f811,0x1d3a,0x11d0,[0x89,0x1f,0x00,0xaa,0x00,0x4b,0x2e,0x24]);
const I_LOCATOR:Guid=Guid(0xdc12a687,0x737f,0x11cf,[0x88,0x4d,0x00,0xaa,0x00,0x4b,0x2e,0x24]);
const ENUMERATOR:Guid=Guid(0xbcde0395,0xe52f,0x467c,[0x8e,0x3d,0xc4,0x57,0x92,0x91,0x69,0x2e]);
const I_ENUMERATOR:Guid=Guid(0xa95664d2,0x9614,0x4f35,[0xa7,0x46,0xde,0x8d,0xb6,0x36,0x17,0xe6]);
const I_VOLUME:Guid=Guid(0x5cdf2c82,0x841e,0x4546,[0x97,0x22,0x0c,0xf7,0x40,0x78,0x22,0x9a]);

#[link(name="ole32")]
extern "system" {
    fn CoInitializeEx(reserved:P,flags:u32)->Hr;
    fn CoUninitialize();
    fn CoTaskMemFree(p:P);
    fn CoCreateInstance(class:&Guid,outer:P,context:u32,id:&Guid,out:*mut P)->Hr;
    fn CoSetProxyBlanket(proxy:P,auth:u32,authz:u32,name:P,level:u32,imp:u32,
        identity:P,capabilities:u32)->Hr;
}
#[link(name="oleaut32")]
extern "system" {
    fn SysAllocString(s:*const u16)->P;
    fn SysFreeString(s:P);
    fn VariantClear(v:*mut Variant)->Hr;
}

fn check(hr:Hr,op:&str)->ResultOf<()> {
    if hr<0 {Err(format!("{op} failed (0x{hr:08X})"))} else {Ok(())}
}
struct Apartment;
impl Apartment {
    fn new()->ResultOf<Self>{
        check(unsafe{CoInitializeEx(null_mut(),0)},"CoInitializeEx")?;
        Ok(Self)
    }
}
impl Drop for Apartment {fn drop(&mut self){unsafe{CoUninitialize()}}}

struct Obj(P);
impl Obj {
    fn take(p:P)->ResultOf<Self>{
        if p.is_null(){Err("Missing COM object".into())} else {Ok(Self(p))}
    }
    unsafe fn create(class:&Guid,iid:&Guid)->ResultOf<Self>{
        let mut p=null_mut();
        check(CoCreateInstance(class,null_mut(),1,iid,&mut p),"CoCreateInstance")?;
        Self::take(p)
    }
    unsafe fn slot(&self,index:usize)->P {
        let table=*(self.0 as *const *const P);
        *table.add(index)
    }
}
impl Drop for Obj {
    fn drop(&mut self){unsafe{
        let release:unsafe extern "system" fn(P)->u32=std::mem::transmute(self.slot(2));
        release(self.0);
    }}
}

// Method indices include the three IUnknown slots. All interfaces stay on
// the thread where CoInitializeEx ran and are released before CoUninitialize.
pub fn mic(toggle:bool)->ResultOf<String>{
    mic_state(toggle).map(|muted|mic_text(muted).into())
}
pub fn mic_text(muted:bool)->&'static str {
    if muted {pick("Microphone: muted","ไมค์: ปิดเสียง")} else {pick("Microphone: on","ไมค์: เปิด")}
}
pub fn mic_state(toggle:bool)->ResultOf<bool>{
    mic_endpoint(|muted|muted!=toggle).map(|(_,muted)|muted)
}
// Choose the new mute state from the current one. Returns the endpoint ID too.
pub fn mic_endpoint(choose:impl FnOnce(bool)->bool)->ResultOf<(String,bool)>{
    let _apt=Apartment::new()?;
    unsafe {
        let devices=Obj::create(&ENUMERATOR,&I_ENUMERATOR)?;
        let default_endpoint:unsafe extern "system" fn(P,i32,i32,*mut P)->Hr=
            std::mem::transmute(devices.slot(4));
        let mut p=null_mut();
        check(default_endpoint(devices.0,1,0,&mut p),"Default capture endpoint")?;
        let endpoint=Obj::take(p)?;
        let get_id:unsafe extern "system" fn(P,*mut *mut u16)->Hr=
            std::mem::transmute(endpoint.slot(5));
        let mut text:*mut u16=null_mut();
        check(get_id(endpoint.0,&mut text),"Capture endpoint ID")?;
        if text.is_null(){return Err("Missing capture endpoint ID".into());}
        let len=(0..).take_while(|&i|*text.add(i)!=0).count();
        let id=String::from_utf16_lossy(std::slice::from_raw_parts(text,len));
        CoTaskMemFree(text.cast());
        let activate:unsafe extern "system" fn(P,&Guid,u32,P,*mut P)->Hr=
            std::mem::transmute(endpoint.slot(3));
        p=null_mut();
        check(activate(endpoint.0,&I_VOLUME,23,null_mut(),&mut p),"IAudioEndpointVolume")?;
        let volume=Obj::take(p)?;
        let set:unsafe extern "system" fn(P,i32,P)->Hr=std::mem::transmute(volume.slot(14));
        let get:unsafe extern "system" fn(P,*mut i32)->Hr=std::mem::transmute(volume.slot(15));
        let mut muted=0;
        check(get(volume.0,&mut muted),"GetMute")?;
        let wanted=choose(muted!=0);
        if wanted!=(muted!=0) {
            check(set(volume.0,wanted as i32,null_mut()),"SetMute")?;
            check(get(volume.0,&mut muted),"Verify mute")?;
            if (muted!=0)!=wanted {return Err("Mute state did not change".into());}
        }
        Ok((id,muted!=0))
    }
}

struct Bstr(P);
impl Bstr {
    fn new(s:&str)->ResultOf<Self>{
        let w:Vec<u16>=s.encode_utf16().chain([0]).collect();
        let p=unsafe{SysAllocString(w.as_ptr())};
        if p.is_null(){Err("Cannot allocate BSTR".into())}else{Ok(Self(p))}
    }
}
impl Drop for Bstr {fn drop(&mut self){unsafe{SysFreeString(self.0)}}}
#[repr(C)]
struct Variant {kind:u16,reserved:[u16;3],data:[u64;2]}
impl Drop for Variant {fn drop(&mut self){unsafe{VariantClear(self);}}}

unsafe fn event_id(obj:&Obj)->ResultOf<u32>{
    let get:unsafe extern "system" fn(P,*const u16,i32,*mut Variant,P,P)->Hr=
        std::mem::transmute(obj.slot(4));
    let key:Vec<u16>="EventID".encode_utf16().chain([0]).collect();
    let mut v=Variant{kind:0,reserved:[0;3],data:[0;2]};
    check(get(obj.0,key.as_ptr(),0,&mut v,null_mut(),null_mut()),"EventID")?;
    match v.kind {
        2|18=>Ok(v.data[0] as u16 as u32),
        3|19|22|23=>Ok(v.data[0] as u32),
        17=>Ok(v.data[0] as u8 as u32),
        _=>Err(format!("Unexpected EventID type {}",v.kind))
    }
}

fn connect_wmi()->ResultOf<Obj> {
    unsafe {
        let locator=Obj::create(&LOCATOR,&I_LOCATOR)?;
        let connect:unsafe extern "system" fn(P,P,P,P,P,i32,P,P,*mut P)->Hr=
            std::mem::transmute(locator.slot(3));
        let ns=Bstr::new(r"ROOT\WMI")?;
        let n=null_mut();
        let mut p=n;
        check(connect(locator.0,ns.0,n,n,n,0x80,n,n,&mut p),"ROOT\\WMI")?;
        let service=Obj::take(p)?;
        check(CoSetProxyBlanket(service.0,10,0,n,3,3,n,0),"WMI proxy")?;
        Ok(service)
    }
}

pub fn init()->ResultOf<()> {
    let _apt=Apartment::new()?;
    let service=connect_wmi()?;
    unsafe{initialize_wmi(&service)}
}

pub fn listen(mut emit:impl FnMut(u32))->ResultOf<()> {
    let _apt=Apartment::new()?;
    let service=connect_wmi()?;
    unsafe {
        let n=null_mut();
        let mut p;
        let query:unsafe extern "system" fn(P,P,P,i32,P,*mut P)->Hr=
            std::mem::transmute(service.slot(22));
        let wql=Bstr::new("WQL")?;
        let filter=Bstr::new("SELECT * FROM AsusAtkWmiEvent")?;
        p=n;
        check(query(service.0,wql.0,filter.0,0x30,n,&mut p),"AsusAtkWmiEvent")?;
        let events=Obj::take(p)?;
        let next:unsafe extern "system" fn(P,i32,u32,*mut P,*mut u32)->Hr=
            std::mem::transmute(events.slot(4));
        let _subscription=crate::service::Subscription::ready();
        println!("WMI subscribed. Waiting for Fn+F7 or another firmware key...");
        loop {
            let mut count=0;
            p=n;
            let hr=next(events.0,5000,1,&mut p,&mut count);
            check(hr,"WMI Next")?;
            if count==0 {
                if hr==0x40004 {continue;}
                return Err(format!("WMI stream closed ({hr:#x})"));
            }
            let obj=Obj::take(p)?;
            emit(event_id(&obj)?);
        }
    }
}

// Included by com.rs. Invoke only the documented INIT on this model's ATK node.
// Use the input signature supplied by the provider. Never guess a method ID.
unsafe fn initialize_wmi(service:&Obj)->ResultOf<()>{
    let n=null_mut();
    let mut p=n;
    let class=Bstr::new("AsusAtkWmi_WMNB")?;
    let get_class:unsafe extern "system" fn(P,P,i32,P,*mut P,P)->Hr=
        std::mem::transmute(service.slot(6));
    check(get_class(service.0,class.0,0,n,&mut p,n),"Get WMNB class")?;
    let schema=Obj::take(p)?;
    let method=Bstr::new("INIT")?;
    let get_method:unsafe extern "system" fn(P,P,i32,*mut P,*mut P)->Hr=
        std::mem::transmute(schema.slot(19));
    p=n;
    check(get_method(schema.0,method.0,0,&mut p,null_mut()),"Get WMNB.INIT")?;
    let input=if p.is_null(){None}else{
        let signature=Obj::take(p)?;
        let spawn:unsafe extern "system" fn(P,i32,*mut P)->Hr=
            std::mem::transmute(signature.slot(15));
        p=n;
        check(spawn(signature.0,0,&mut p),"Create INIT input")?;
        let args=Obj::take(p)?;
        let begin:unsafe extern "system" fn(P,i32)->Hr=std::mem::transmute(signature.slot(8));
        let next:unsafe extern "system" fn(P,i32,*mut P,*mut Variant,*mut i32,P)->Hr=
            std::mem::transmute(signature.slot(9));
        let put:unsafe extern "system" fn(P,P,i32,*const Variant,i32)->Hr=
            std::mem::transmute(args.slot(5));
        let end:unsafe extern "system" fn(P)->Hr=std::mem::transmute(signature.slot(10));
        check(begin(signature.0,0x40),"INIT input fields")?;
        loop {
            let mut name=n;
            let mut kind=0;
            let hr=next(signature.0,0,&mut name,null_mut(),&mut kind,n);
            check(hr,"INIT field")?;
            if hr==0x40005 || name.is_null(){break;}
            let key=Bstr(name);
            if !matches!(kind,3|19) {return Err(format!("Unexpected INIT parameter type {kind}"));}
            let zero=Variant{kind:3,reserved:[0;3],data:[0;2]};
            check(put(args.0,key.0,0,&zero,0),"Set INIT input")?;
        }
        check(end(signature.0),"End INIT input")?;
        Some(args)
    };
    let path=Bstr::new(r#"AsusAtkWmi_WMNB.InstanceName="ACPI\\PNP0C14\\ATK_0""#)?;
    let exec:unsafe extern "system" fn(P,P,P,i32,P,P,*mut P,P)->Hr=
        std::mem::transmute(service.slot(24));
    p=n;
    check(exec(service.0,path.0,method.0,0,n,input.as_ref().map_or(n,|v|v.0),&mut p,n),
        "Execute WMNB.INIT")?;
    if !p.is_null() {
        let result=Obj::take(p)?;
        let get:unsafe extern "system" fn(P,*const u16,i32,*mut Variant,P,P)->Hr=
            std::mem::transmute(result.slot(4));
        let mut v=Variant{kind:0,reserved:[0;3],data:[0;2]};
        let name=crate::wide("Result");
        if get(result.0,name.as_ptr(),0,&mut v,n,n)>=0 && matches!(v.kind,3|19) {
            if v.data[0] as u32!=1 {return Err(format!("INIT returned {:#x}",v.data[0] as u32));}
            println!("WMNB.INIT confirmed (1)");
            return Ok(());
        }
    }
    println!("WMNB.INIT sent. Waiting for a real Fn event to confirm.");
    Ok(())
}


pub fn with_shell<T>(work:impl FnOnce()->Result<T,String>)->Result<T,String>{
    check(unsafe{CoInitializeEx(null_mut(),2|4)},"Shell COM")?;
    let _apt=Apartment;
    work()
}
