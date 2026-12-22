use super::R;
pub(super) fn decode(flags:u64,index:usize,enabled:bool)->R<(u64,bool)> {
    if flags&16==0 {return Ok((flags,false))}
    if !enabled || !matches!(flags,17|21) || index<3 || index>=515 || index%2==0 {
        return Err("unexpected account store tag".into());
    }
    Ok((flags&!16,true))
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test]fn marker_matrix(){
    for i in 0..=515 {
        for tag in 0..64 {
            for enabled in [false,true] {
                let actual=decode(tag,i,enabled);
                if tag&16==0 {assert_eq!(actual.unwrap(),(tag,false))}
                else if enabled && matches!(tag,17|21) && (3..515).contains(&i) && i%2==1 {
                    assert_eq!(actual.unwrap(),(tag-16,true));
                } else {assert!(actual.is_err())}
            }
        }
    }
 }
}
