-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/- judge TEXT SYSCALLS          : the upgrade's answer for every moment, and whether the gate opens
   judge TEXT SYSCALLS CASES    : for each line `moment file` of CASES what an engine has to do with this program -/
import Rule
import Decisions
open Gate LeanSvmJit.Sbpf

def words (s : String) : String := " ".intercalate ((s.split Char.isWhitespace).toList.map (·.toString) |>.filter (· ≠ ""))
def has (text quote : String) : Bool := words quote ≠ "" && ((words text).splitOn (words quote)).length > 1

def name (m : Moment) : String := ((reprStr m).splitOn ".").getLast!

def main (args : List String) : IO UInt32 := do
  let text ← IO.FS.readFile args[0]!
  let net : Net := ⟨(words (← IO.FS.readFile args[1]!)).splitOn " "⟩
  let u := Rule.upgrade
  let mut bad := false
  if args.length < 3 then
    for m in Moment.all do
      if m.examinesCode then
        let quote := match u.answer m with | .rejects q => some ("rejected", q) | .accepts q => some ("not rejected", q) | .silent => none
        match quote with
        | some (what, q) =>
          IO.println s!"{name m}: {what}. The text: \"{words q}\""
          unless has text q do
            bad := true
            IO.println "  REFUSED: this sentence is not in the text"
        | none => match decisions.find? (·.moment == m) with
          | some d => IO.println s!"{name m}: {if d.rejects then "rejected" else "not rejected"}. The text says nothing; a person decided: {d.reason}"
          | none => IO.println s!"{name m}: GAP. The text says nothing"
    if (net.syscalls.any fun s => u.extraUnits (number s) > 0) then
      for s in net.syscalls do
        if u.extraUnits (number s) > 0 then IO.println s!"{s}: {u.extraUnits (number s)} compute units more. The text: \"{words u.unitsQuote}\""
      unless has text u.unitsQuote do
        bad := true
        IO.println "  REFUSED: this sentence is not in the text"
    let gaps := u.gaps decisions
    if gaps ≠ [] then
      bad := true
      IO.println s!"REFUSED: the text doesn't say what happens at {", ".intercalate (gaps.map name)}"
    unless bad do IO.println "ACCEPTED"
    return if bad then 1 else 0
  if u.gaps decisions ≠ [] then throw (.userError "no verdict on any program while the text has a gap that nobody has decided")
  for line in (← IO.FS.readFile args[2]!).splitOn "\n" do
    match line.splitOn " " with
    | [m, file] =>
      let some m := Moment.all.find? (name · == m) | throw (.userError s!"no moment {m}")
      match parseElf (← IO.FS.readBinFile file) with
      | .ok elf => IO.println (if u.mustReject decisions net m ⟨elf.version, elf.text⟩ then "reject" else "accept")
      | .error _ => IO.println "invalid"
    | _ => pure ()
  return 0
