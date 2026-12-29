// The last chosen settings, restored when the agent starts after a restart.
// The camera is not stored: Windows itself keeps a device disabled across
// restarts, and changing it here would raise a UAC prompt at every sign-in.
use crate::{com,device::{self,Layer},Handle};
use std::{io::{self,Read,Write},os::windows::ffi::OsStrExt,path::{Path,PathBuf},ptr::null_mut,sync::atomic::{AtomicBool,Ordering},time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Key {Mic,Pad,Light,Fn,Fan,Battery,Language}
impl Key {
    fn name(self)->&'static str {
        match self {
            Self::Mic=>"mic_muted",Self::Pad=>"touchpad",Self::Light=>"keyboard_light",
            Self::Fn=>"fn_mode",Self::Fan=>"fan_mode",Self::Battery=>"charge_limit",
            Self::Language=>"language",
        }
    }
    // How each value appears in the file, indexed by value. Empty: a number.
    fn words(self)->&'static [&'static str] {
        match self {
            Self::Mic|Self::Pad=>&["false","true"],
            Self::Fn=>&["\"hotkeys\"","\"f1-f12\""],
            Self::Fan=>&["\"normal\"","\"quiet\"","\"performance\""],
            Self::Language=>&["\"en\"","\"th\""],
            Self::Light|Self::Battery=>&[],
        }
    }
    pub fn valid(self,value:u32)->bool {
        match self {
            Self::Light=>value<=3,
            Self::Fan=>value<=2,
            Self::Battery=>matches!(value,60|80|100),
            _=>value<=1,
        }
    }
}

// Set once this process has sent INIT, which must precede firmware commands.
pub static FIRMWARE_READY:AtomicBool=AtomicBool::new(false);
// Sleep or hibernation can reset the fan mode and the charge limit.
static RESUMED:AtomicBool=AtomicBool::new(false);
pub fn resumed(){RESUMED.store(true,Ordering::Release);}

// config.toml holds flat `key = value` lines, so a small reader is enough.
// Other lines, such as comments, stay as the user wrote them.
fn entry(line:&str,key:Key)->Option<&str>{
    let (name,value)=line.split_once('=')?;
    (name.trim()==key.name()).then(||value.split('#').next().unwrap_or("").trim())
}
fn find(text:&str,key:Key)->Option<u32>{
    let value=text.trim_start_matches('\u{feff}').lines().find_map(|l|entry(l,key))?;
    let words=key.words();
    if words.is_empty() {value.parse().ok().filter(|v|key.valid(*v))}
    else {words.iter().position(|word|*word==value).map(|i|i as u32)}
}
fn replace(text:&str,key:Key,value:u32)->String{
    let value=key.words().get(value as usize).map_or(value.to_string(),|word|word.to_string());
    let new=format!("{} = {value}",key.name());
    let mut lines:Vec<&str>=text.trim_start_matches('\u{feff}').lines().collect();
    match lines.iter().position(|l|entry(l,key).is_some()) {
        Some(i)=>lines[i]=&new,
        None=>lines.push(&new),
    }
    lines.join("\n")+"\n"
}

fn path()->Option<PathBuf>{Some(std::env::current_exe().ok()?.with_file_name("config.toml"))}

const HEADER:&str="# VivoFn settings. Manual edits apply after a restart.\n";

#[repr(C)]
struct Security {size:u32,descriptor:Handle,inherit:i32}
#[link(name="advapi32")]
extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text:*const u16,revision:u32,
        out:*mut Handle,size:*mut u32)->i32;
}
#[link(name="kernel32")]
extern "system" {
    fn CreateFileW(name:*const u16,access:u32,share:u32,security:*const Security,
        create:u32,flags:u32,template:Handle)->Handle;
    fn CloseHandle(h:Handle)->i32;
    fn LocalFree(memory:Handle)->Handle;
}
// Users cannot write in Program Files. The service creates this one file with
// write access for signed-in users. The folder must stay protected, because
// the service runs VivoFn.exe from it as LocalSystem. An existing file is
// never touched, so the service cannot be led to open up some other file.
fn create_shared(path:&Path)->io::Result<()>{
    let name:Vec<u16>=path.as_os_str().encode_wide().chain([0]).collect();
    // Full control for SYSTEM and Administrators, read and write (not delete)
    // for interactive users.
    let rules=crate::wide("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x12019f;;;IU)");
    unsafe {
        let mut descriptor=null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(rules.as_ptr(),1,&mut descriptor,null_mut())==0 {
            return Err(io::Error::last_os_error());
        }
        let security=Security{size:std::mem::size_of::<Security>() as u32,descriptor,inherit:0};
        let file=CreateFileW(name.as_ptr(),0x40000000,0,&security,1,0x80,null_mut()); // CREATE_NEW
        let error=io::Error::last_os_error();
        LocalFree(descriptor);
        if file as isize==-1 {
            return if error.kind()==io::ErrorKind::AlreadyExists {Ok(())} else {Err(error)};
        }
        CloseHandle(file);
    }
    Ok(())
}
pub fn create_config(){
    if let Some(Err(e))=path().map(|p|create_shared(&p)) {println!("config.toml: {e}");}
}
// Written in place: signed-in users may not rename files in Program Files.
fn store(path:&Path,text:&str)->io::Result<()>{
    let mut file=std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    file.write_all(text.as_bytes())?;
    file.set_len(text.len() as u64)?;
    file.sync_all()
}
pub fn load(key:Key)->Option<u32>{
    // The service reads this file too, and any signed-in user can write it.
    let mut text=String::new();
    std::fs::File::open(path()?).ok()?.take(64*1024).read_to_string(&mut text).ok()?;
    find(&text,key)
}

// Always start from the file: --hotkeys-first may write it from another process.
pub fn try_save(key:Key,value:u32)->io::Result<()>{
    let path=path().ok_or(io::ErrorKind::NotFound)?;
    let mut text=match std::fs::read_to_string(&path){
        Ok(text)=>text,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>String::new(),
        Err(e)=>return Err(e),
    };
    if find(&text,key)==Some(value){return Ok(());}
    if text.is_empty() {text=HEADER.into();}
    store(&path,&replace(&text,key,value))
}
pub fn save(key:Key,value:u32){
    if let Err(e)=try_save(key,value){println!("{key:?} state not saved: {e}");}
}

struct Pending {key:Key,value:u32,tries:u32,next:Instant}
impl Pending {
    // Audio and the driver may still be starting at sign-in. The touchpad
    // chord is a toggle, so send it only a few times.
    fn new(key:Key)->Option<Self>{
        load(key).map(|value|Self{key,value,tries:if key==Key::Pad {3} else {24},next:Instant::now()})
    }
}

pub struct Memory {
    pending:Vec<Pending>,
    mic:Option<(String,bool)>,
    pad:Option<bool>,
}
impl Memory {
    pub fn load()->Self {
        let pending=[Key::Mic,Key::Pad,Key::Light,Key::Fn,Key::Fan,Key::Battery]
            .into_iter().filter_map(Pending::new).collect();
        Self{pending,mic:None,pad:None}
    }

    // A key press overrides whatever was still waiting to be restored.
    pub fn pressed(&mut self,key:Key){self.pending.retain(|p|p.key!=key);}

    // Returns a message for each setting that could not be restored.
    pub fn tick(&mut self,modes:&mut device::FnMode)->Vec<String>{
        let mut failed=Vec::new();
        if RESUMED.swap(false,Ordering::AcqRel) {
            for key in [Key::Fan,Key::Battery] {
                self.pressed(key);
                self.pending.extend(Pending::new(key));
            }
        }
        self.pending.retain_mut(|p|{
            let ready=match p.key {
                Key::Mic|Key::Language=>true,
                Key::Pad=>device::shell_ready(),
                Key::Light|Key::Fn|Key::Fan|Key::Battery=>FIRMWARE_READY.load(Ordering::Acquire),
            };
            if !ready || Instant::now()<p.next {return true;}
            // The panel may have saved a newer choice while this one was waiting.
            if matches!(p.key,Key::Fan|Key::Battery) {p.value=load(p.key).unwrap_or(p.value);}
            match apply(p.key,p.value,modes) {
                Ok(())=>{println!("Restored {:?} = {}",p.key,p.value);false}
                Err(e)=>{
                    p.tries-=1;
                    p.next=Instant::now()+Duration::from_secs(5);
                    if p.tries==0 {failed.push(format!("{:?} not restored: {e}",p.key));}
                    p.tries>0
                }
            }
        });
        self.observe();
        failed
    }

    // Mic and touchpad can also change in Windows Settings. Follow those
    // changes, but not a switch to another default mic with its own mute state.
    fn observe(&mut self){
        let waiting=|key|self.pending.iter().any(|p|p.key==key);
        if !waiting(Key::Mic) {
            if let Ok(now)=com::mic_endpoint(|muted|muted) {
                let changed=self.mic.as_ref().is_some_and(|old|old.0==now.0 && old.1!=now.1);
                if changed || (self.mic.is_none() && load(Key::Mic).is_none()) {
                    save(Key::Mic,now.1 as u32);
                }
                self.mic=Some(now);
            }
        }
        if !waiting(Key::Pad) {
            if let Ok(now)=device::pad_enabled() {
                let changed=self.pad.is_some_and(|old|old!=now);
                if changed || (self.pad.is_none() && load(Key::Pad).is_none()) {
                    save(Key::Pad,now as u32);
                }
                self.pad=Some(now);
            }
        }
    }
}

fn layer(value:u32)->Layer {if value==0 {Layer::Hotkeys} else {Layer::Function}}

// The service calls this at boot and after resume, before anyone signs in.
// The desktop agent restores the mic and touchpad, which need a user session.
pub fn restore_firmware()->Result<(),String>{
    let mut errors=Vec::new();
    for key in [Key::Light,Key::Fn,Key::Fan,Key::Battery] {
        let Some(value)=load(key) else {continue;};
        let result=match key {
            Key::Light=>device::set_light(value),
            Key::Fn=>device::set_layer(layer(value)),
            Key::Fan=>device::set_fan_mode(value),
            Key::Battery=>device::set_battery_limit(value),
            Key::Mic|Key::Pad|Key::Language=>Ok(()),
        };
        if let Err(e)=result {errors.push(format!("{key:?}: {e}"));}
    }
    if errors.is_empty() {Ok(())} else {Err(errors.join(" | "))}
}

fn apply(key:Key,value:u32,modes:&mut device::FnMode)->Result<(),String>{
    match key {
        // Never open a mic unasked. Windows keeps an unmuted mic unmuted.
        Key::Mic=>if value==1 {com::mic_endpoint(|_|true).map(drop)} else {Ok(())},
        Key::Pad=>device::set_pad(value==1),
        Key::Light=>device::set_light(value),
        Key::Fan=>device::set_fan_mode(value),
        Key::Battery=>device::set_battery_limit(value),
        Key::Language=>Ok(()),
        Key::Fn=>modes.select(Some(layer(value))).map(drop),
    }
}

// Record the outcome of a successful key press. FnMode and the panel save their own.
pub fn remember(key:Key){
    let value=match key {
        Key::Mic=>com::mic_state(false).map(u32::from),
        Key::Pad=>device::pad_enabled().map(u32::from),
        Key::Light=>device::light_level(),
        Key::Fn|Key::Fan|Key::Battery|Key::Language=>return,
    };
    match value {
        Ok(value)=>save(key,value),
        Err(e)=>println!("{key:?} state not saved: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn values_survive_other_updates(){
        let text=replace("# mine\ncharge_limit=60 # note\n",Key::Mic,1);
        let text=replace(&text,Key::Light,2);
        let text=replace(&text,Key::Fan,1);
        let text=replace(&text,Key::Fn,1);
        let text=replace(&text,Key::Light,3);
        assert_eq!(text,"# mine\ncharge_limit=60 # note\nmic_muted = true\nkeyboard_light = 3\nfan_mode = \"quiet\"\nfn_mode = \"f1-f12\"\n");
        assert_eq!(find(&text,Key::Mic),Some(1));
        assert_eq!(find(&text,Key::Light),Some(3));
        assert_eq!(find(&text,Key::Fan),Some(1));
        assert_eq!(find(&text,Key::Fn),Some(1));
        assert_eq!(find(&text,Key::Battery),Some(60));
        assert_eq!(find(&text,Key::Pad),None);
    }
    #[test] fn invalid_values_are_never_applied(){
        for text in ["keyboard_light=4","keyboard_light=-1","keyboard_light=","keyboard_light","#keyboard_light=1","\0\0"] {
            assert_eq!(find(text,Key::Light),None);
        }
        for text in ["mic_muted = 2","mic_muted = 1","mic_muted = \"true\""] {
            assert_eq!(find(text,Key::Mic),None);
        }
        for text in ["fan_mode = 1","fan_mode = \"turbo\"","fan_mode = quiet"] {
            assert_eq!(find(text,Key::Fan),None);
        }
        for text in ["charge_limit=0","charge_limit=1","charge_limit=81"] {
            assert_eq!(find(text,Key::Battery),None);
        }
        assert_eq!(find("language = \"th\"",Key::Language),Some(1));
        assert_eq!(find("language = \"fr\"",Key::Language),None);
        assert_eq!(find("\u{feff}charge_limit = 80\r\n",Key::Battery),Some(80));
    }
    #[test]
    #[ignore="Changes the real fan mode and keyboard light, then restores them"]
    fn service_restores_the_saved_firmware_settings(){
        let original=(device::fan_mode().unwrap(),device::light_level().unwrap());
        let config=path().unwrap(); // beside the test executable
        store(&config,"fan_mode = \"quiet\"\nkeyboard_light = 2\n").unwrap();
        // What the firmware might hold after a restart.
        device::set_fan_mode(0).unwrap();
        device::set_light(0).unwrap();
        let result=restore_firmware();
        let restored=(device::fan_mode(),device::light_level());
        let cleanup=(device::set_fan_mode(original.0),device::set_light(original.1));
        std::fs::remove_file(config).unwrap();
        assert_eq!(result,Ok(()));
        assert_eq!(restored,(Ok(1),Ok(2)));
        assert_eq!(cleanup,(Ok(()),Ok(())));
    }
    #[test] fn shared_file_is_created_once_and_rewritten_in_place(){
        let path=std::env::temp_dir().join(format!("vivofn-config-{}.toml",std::process::id()));
        create_shared(&path).unwrap();
        store(&path,"charge_limit = 100\n").unwrap();
        store(&path,"a = 1\n").unwrap();
        create_shared(&path).unwrap(); // must keep the existing content
        let text=std::fs::read_to_string(&path);
        let acl=std::process::Command::new("icacls").arg(&path).output();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(text.unwrap(),"a = 1\n");
        let acl=String::from_utf8_lossy(&acl.unwrap().stdout).into_owned();
        assert!(acl.contains("INTERACTIVE:(R,W)"),"{acl}");
        assert_eq!(acl.matches(":(").count(),3,"{acl}");
    }
}
