use std::{env,fs,path::PathBuf,process::{Command,exit}};
fn main(){
 let mut a=env::args().skip(1).collect::<Vec<_>>();
 let compiler=a.remove(0);
 let name=a.windows(2).find(|x|x[0]=="--crate-name").map(|x|x[1].clone()).unwrap_or_default();
 let gpu=matches!(name.as_str(),"larp_gpu"|"larp_hle"|"larp_shader");
 let mut out=None;
 if gpu && !a.iter().any(|arg|arg=="--test") {
    let dir=PathBuf::from(&a[a.iter().position(|v|v=="--out-dir").unwrap()+1]);
    let suffix=a.iter().find_map(|v|v.strip_prefix("extra-filename=")).unwrap();
    out=Some(dir.join(format!("lib{name}{suffix}.rlib")));
    let opts=a.iter_mut().find(|v|v.starts_with("--emit=")).unwrap();
    assert!(opts.contains("link")&&opts.contains("metadata"));
    *opts="--emit=dep-info,link".into();
 }
 if name=="larp_gpu" || name=="larp_hle" || name=="ViceMeridianCore" {a.push("-Csave-temps".into());}
 if let Some(lib)=out.as_ref() {
    let dirs=|| fs::read_dir(lib.parent().unwrap()).unwrap().flatten()
        .map(|e|e.path()).filter(|p|p.extension().is_some_and(|x|x=="temp-archive"))
        .collect::<Vec<_>>();
    let before=dirs();
    let result=Command::new(compiler).args(a).output().unwrap();
    use std::io::Write;
    std::io::stdout().write_all(&result.stdout).unwrap();
    let msg=String::from_utf8_lossy(&result.stderr);
    let mut recovered=false;
    if !result.status.success() && msg.contains("failed to rename archive file")
        && msg.contains("os error 32") && msg.contains(lib.file_name().unwrap().to_str().unwrap())
        && msg.lines().filter(|l|l.contains("\"level\":\"error\"") && !l.contains("aborting due")).count()==1 {
        let new=dirs().into_iter().filter(|p|!before.contains(p)).collect::<Vec<_>>();
        if let [dir]=new.as_slice() {
            let tmp=dir.join("tmp.a");
            let data=fs::read(&tmp).unwrap();
            let tag=lib.file_stem().unwrap().to_str().unwrap().trim_start_matches("lib");
            assert!(data.starts_with(b"!<arch>\n") && data[..data.len().min(8<<20)].windows(tag.len()).any(|w|w==tag.as_bytes()));
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(200));
                if fs::rename(&tmp,lib).is_ok() {
                    assert!(fs::read(lib).unwrap()==data);
                    eprintln!("Retried archive rename after Windows sharing violation: {tag}");
                    recovered=true;break
                }
            }
        }
    }
    if !recovered {
        std::io::stderr().write_all(&result.stderr).unwrap();
        if !result.status.success(){exit(result.status.code().unwrap_or(1))}
    } else {
        for line in msg.lines().filter(|l|!l.contains("\"level\":\"error\"") && !l.contains("aborting due")) {eprintln!("{line}")}
    }
 } else {
    let status=Command::new(compiler).args(a).status().unwrap();
    if !status.success(){exit(status.code().unwrap_or(1))}
 }
 if let Some(lib)=out{
    let archive=fs::read(&lib).unwrap();
    assert_eq!(&archive[..8],b"!<arch>\n");
    let mut i=8;
    let b=loop {
        let h=&archive[i..i+60];
        assert_eq!(&h[58..],b"\x60\n");
        let n=std::str::from_utf8(&h[48..58]).unwrap().trim().parse::<usize>().unwrap();
        i+=60;
        if h.starts_with(b"lib.rmeta/") {break &archive[i..i+n]}
        i+=n+(n%2);
    };
    assert_eq!(&b[20..26],b".rmeta");
    let size=u32::from_le_bytes(b[36..40].try_into().unwrap()) as usize;
    let offset=u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize;
    let data=&b[offset..offset+size];
    assert!(data.starts_with(b"rust\0"));
    fs::write(lib.with_extension("rmeta"),data).unwrap();
 }
}