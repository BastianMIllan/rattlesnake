import Reader.Program
open Reader

/-- input: messages as (u16 length, bytes); output for each: u8 status, u32 length of the text, text -/
partial def loop (which : Bytes → Nat × Bytes) (d : ByteArray) (i : Nat) (h : IO.FS.Stream) : IO Unit := do
  if i + 2 ≤ d.size then
    let n := (d.get! i).toNat + 256 * (d.get! (i+1)).toNat
    let b := (d.extract (i+2) (i+2+n)).toList
    let (c, t) := which b
    let l := t.length
    h.write (ByteArray.mk #[UInt8.ofNat c, UInt8.ofNat l, UInt8.ofNat (l / 256), UInt8.ofNat (l / 65536), 0])
    h.write (ByteArray.mk t.toArray)
    loop which d (i+2+n) h

def showRows (t : Bytes) : String :=
  String.join ((rows t).map fun r =>
    let st := r.style.toNat
    s!"{st % 128}{if st ≥ 128 then "+" else " "} {String.ofList (r.text.map fun c => Char.ofNat c.toNat)}\n")

def main (args : List String) : IO Unit := do
  match args with
  | ["spec", f] => loop Read (← IO.FS.readBinFile f) 0 (← IO.getStdout)
  | ["machine", f] => loop (device groups) (← IO.FS.readBinFile f) 0 (← IO.getStdout)
  | ["show", f] =>
    let (c, t) := Read (← IO.FS.readBinFile f).toList
    IO.print s!"status {c}\n{showRows t}"
  | ["code", d] =>
    unless (mainC groups).fits && refuseC.fits do throw (IO.userError "a number does not fit")
    unless (mainC groups).calls (subs groups) && refuseC.calls [] && (subs groups).all (·.fits) do
      throw (IO.userError "a call without its subroutine")
    unless (mainC groups).depth ≤ 14 do throw (IO.userError "too many frames")
    IO.println s!"frames: {(mainC groups).depth}"
    let cs := (subs groups).map (fun a => code a ++ [40])
    let mut o := 2 * cs.length
    let mut ix : Bytes := []
    for c in cs do
      ix := ix ++ u16 o
      o := o + c.length
    IO.FS.writeBinFile (d ++ "/subs.code") (ByteArray.mk (ix ++ cs.flatten).toArray)
    IO.FS.writeBinFile (d ++ "/main.code") (ByteArray.mk (code (mainC groups) ++ [0]).toArray)
    IO.FS.writeBinFile (d ++ "/refuse.code") (ByteArray.mk (code refuseC ++ [0]).toArray)
  | _ => IO.eprintln "reader spec FILE | machine FILE | show MESSAGE | code FOLDER"
