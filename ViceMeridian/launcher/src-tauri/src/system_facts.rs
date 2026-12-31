use crate::hardware::Hardware;
use std::{path::Path,process::Command,sync::OnceLock};

#[derive(serde::Serialize)]
pub(crate) struct Details {
    #[serde(flatten)]
    hardware:Hardware,
    #[serde(flatten)]
    facts:Facts,
}

#[derive(Default,serde::Serialize)]
#[serde(rename_all="camelCase")]
struct Facts {
    cpu_model:String,
    system_ram:String,
    memory_spec:String,
    core_disk:String,
    game_disk:String,
}

pub(crate) fn details(core:&Path,game:&Path)->Details {
    let hardware=crate::hardware::detect();
    let facts=collect(&hardware,core,game);
    Details{hardware,facts}
}

fn cpu()->String {
    static NAME:OnceLock<String>=OnceLock::new();
    NAME.get_or_init(||{
        #[cfg(target_arch="x86_64")]
        {
            use std::arch::x86_64::__cpuid;
            let mut bytes=Vec::new();
            if __cpuid(0x80000000).eax>=0x80000004 {
                for leaf in 0x80000002..=0x80000004 {
                    let r=__cpuid(leaf);
                    for n in [r.eax,r.ebx,r.ecx,r.edx] {bytes.extend(n.to_le_bytes());}
                }
            }
            String::from_utf8_lossy(&bytes).trim_matches('\0').split_whitespace()
                .collect::<Vec<_>>().join(" ").replace("(R)","").replace("(TM)","")
        }
        #[cfg(not(target_arch="x86_64"))]
        {String::new()}
    }).clone()
}

fn letter(p:&Path)->Option<char>{
    let path=p.to_str()?.as_bytes();
    if path.len()<3 || path[1]!=b':' || !matches!(path[2],b'\\'|b'/') || !path[0].is_ascii_alphabetic(){return None;}
    Some(path[0].to_ascii_uppercase() as char)
}

#[cfg(windows)]
fn disk_type(letter:char)->&'static str {
    use std::os::windows::{io::AsRawHandle,fs::OpenOptionsExt};
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(handle:*mut std::ffi::c_void,code:u32,input:*const u32,input_size:u32,
            output:*mut u8,output_size:u32,n:*mut u32,overlapped:*mut std::ffi::c_void)->i32;
    }
    let Ok(file)=std::fs::OpenOptions::new().access_mode(0).share_mode(3).open(format!(r"\\.\{letter}:")) else{return ""};
    let query=[7u32,0,0]; // StorageDeviceSeekPenaltyProperty, PropertyStandardQuery
    let mut response=[0u8;12];
    let mut n=0;
    // SAFETY: synchronous read-only query with buffers matching the supplied lengths.
    let ok=unsafe{DeviceIoControl(file.as_raw_handle(),0x2d1400,query.as_ptr(),12,
        response.as_mut_ptr(),12,&mut n,std::ptr::null_mut())};
    if ok==0 || n<9 {return "";}
    match response[8] {0=>" SSD",1=>" HDD",_=>""}
}

#[cfg(windows)]
fn volume(drive:Option<char>)->String {
    use windows::{core::HSTRING,Win32::Storage::FileSystem::{GetDiskFreeSpaceExW,GetDriveTypeW}};
    let Some(d)=drive else{return String::new()};
    let root=HSTRING::from(format!("{d}:\\"));
    let mut free=0u64;
    let mut total=0u64;
    // SAFETY: local drive root and valid output pointers. Avoid network probes.
    if unsafe{GetDriveTypeW(&root)}!=3 {return format!("{d}:");}
    let kind=disk_type(d);
    if unsafe{GetDiskFreeSpaceExW(&root,Some(&mut free),Some(&mut total),None)}.is_err(){return format!("{d}:{kind}");}
    format!("{d}:{kind} | {:.0} of {:.0} GiB free",free as f64/1073741824.,total as f64/1073741824.)
}

#[cfg(not(windows))]
fn volume(_:Option<char>)->String {String::new()}

fn collect(hw:&Hardware,core:&Path,game:&Path)->Facts {
    let mut facts=Facts{cpu_model:cpu(),core_disk:volume(letter(core)),..Facts::default()};
    if letter(core)!=letter(game){facts.game_disk=volume(letter(game));}
    let mut modules=std::collections::BTreeSet::new();
    for m in &hw.memory_modules {
        let kind=crate::memory::memory_type_name(m.memory_type);
        let speed=if m.speed_mts>0 {format!("{} MT/s",m.speed_mts)} else {String::new()};
        let name=if kind=="unknown"{speed}else{format!("{kind} {speed}").trim().to_owned()};
        if !name.is_empty(){modules.insert(name);}
    }
    facts.memory_spec=modules.into_iter().collect::<Vec<_>>().join(", ");
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx,MEMORYSTATUSEX};
        let mut m=MEMORYSTATUSEX{dwLength:std::mem::size_of::<MEMORYSTATUSEX>() as u32,..Default::default()};
        // SAFETY: sized output structure.
        if unsafe{GlobalMemoryStatusEx(&mut m)}.is_ok(){
            facts.system_ram=format!("{:.1} of {:.1} GiB",m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as f64/1073741824.,m.ullTotalPhys as f64/1073741824.);
        }
    }
    facts
}

pub(crate) fn attach(cmd:&mut Command,hw:&Hardware,core:&Path,game:&Path) {
    let f=collect(hw,core,game);
    for (key,value) in [
        ("CPU",f.cpu_model),("GPU",hw.gpu.clone().unwrap_or_default()),
        ("DRIVER",hw.driver.clone().or_else(||hw.driver_version.clone()).unwrap_or_default()),
        ("OS",hw.os.replace(" · "," ")),("RAM",f.system_ram),("DIMMS",f.memory_spec),
        ("CORE_DISK",f.core_disk),("GAME_DISK",f.game_disk)
    ] {cmd.env(format!("MERIDIAN_HW_{key}"),value);}
}

#[test]
fn volume_names_exclude_paths(){
    assert_eq!(letter(Path::new(r"h:\personal\game")),Some('H'));
    for p in ["",r"\\host\share","C:relative","4:/folder"]{assert_eq!(letter(Path::new(p)),None);}
}
#[test]
fn hardware_snapshot_has_no_local_paths(){
    let snapshot=details(Path::new(r"C:\private\core"),Path::new(r"C:\other\game"));
    let v=serde_json::to_value(snapshot).unwrap();
    assert_eq!(v["gameDisk"],"");
    assert!(!v.to_string().contains("private"));
    assert!(v.get("logicalCores").is_some());
    #[cfg(windows)]
    assert!(v["systemRam"].as_str().unwrap().contains("GiB"));
}