// Only for this certified program version and loader.
use std::{fs::File,io::Write,os::fd::AsRawFd,path::PathBuf,sync::Mutex};
use rustix::fs::{memfd_create,fcntl_add_seals,fcntl_get_seals,MemfdFlags,SealFlags};
use super::{Sha256,Digest,HASH,R};
const LENGTH:usize=10_485_715;
const END:usize=0x136f58+9*64;
static ZEROES:[u8;65536]=[0;65536];
fn checked(v:&[u8])->R<&[u8]> {
    if v.len()!=LENGTH || !v[END..].chunks(ZEROES.len()).all(|b| b==&ZEROES[..b.len()]){
        return Err("unrecognized PumpSwap extent".into())
    }
    Ok(&v[..END])
}
pub(super) struct BankImage {
    original:Vec<u8>, file:Mutex<Option<File>>, pub(super) path: PathBuf,
}
impl BankImage {
    pub(super) fn open(v:&[u8])->R<Self>{
        let prefix=checked(v)?;
        if format!("{:x}",Sha256::digest(v))!=HASH {return Err("wrong PumpSwap bank program".into())}
        let mut file=File::from(memfd_create("pump-elf",MemfdFlags::CLOEXEC|MemfdFlags::ALLOW_SEALING)?);
        file.write_all(prefix)?;
        let seals=SealFlags::WRITE|SealFlags::GROW|SealFlags::SHRINK|SealFlags::SEAL;
        fcntl_add_seals(&file,seals)?;
        if !fcntl_get_seals(&file)?.contains(seals)||file.metadata()?.len()!=END as u64{return Err("unsealed program".into())}
        let path=PathBuf::from(format!("/proc/{}/fd/{}",std::process::id(),file.as_raw_fd()));
        if std::fs::read(&path)?!=prefix{return Err("staged program mismatch".into())}
        Ok(Self { original:prefix.to_vec(), file:Mutex::new(Some(file)), path })
    }
    pub(super) fn verify(&self,v:&[u8])->R<()>{
        if self.original!=checked(v)? || self.file.lock().unwrap().is_none(){return Err("changed or closed program".into())}
        Ok(())
    }
    pub(super) fn finish(&self){drop(self.file.lock().unwrap().take().expect("one checked close"));}
}
#[cfg(test)]
mod tests {
    use super::*;
    fn image()->Vec<u8>{std::fs::read("../pump-loader/pumpswap.so").unwrap()}
    #[test] fn exact_extent_and_sealed_lifetime(){
        let v=image();
        let x=BankImage::open(&v).unwrap();
        x.verify(&v).unwrap();
        assert_eq!(std::fs::read(&x.path).unwrap(),&v[..END]);
        let mut f=std::fs::OpenOptions::new().write(true).open(&x.path).unwrap();
        assert!(f.write_all(&[1]).is_err());
        assert!(f.set_len(END as u64-1).is_err());assert!(f.set_len(END as u64+1).is_err());
        drop(f);
        x.verify(&v).unwrap();
        x.finish();
        assert!(x.verify(&v).is_err());
    }
    #[test] fn mutation_at_both_ends_and_in_padding(){
        let mut v=image();
        let x=BankImage::open(&v).unwrap();
        for at in [0,0x120,END/2,END-1,END,END+65535,END+65536,LENGTH-1]{
            v[at]^=1;
            assert!(x.verify(&v).is_err());
            assert!(BankImage::open(&v).is_err());
            v[at]^=1;
        }
        for len in [0,END-1,END,LENGTH-1] {
            assert!(x.verify(&v[..len]).is_err());assert!(BankImage::open(&v[..len]).is_err());
        }
        v.push(0); assert!(x.verify(&v).is_err());assert!(BankImage::open(&v).is_err());
        v.pop();x.verify(&v).unwrap();x.finish();
    }
}
