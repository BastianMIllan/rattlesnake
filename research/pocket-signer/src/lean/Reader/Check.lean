import Reader.Final
import Reader.Amount
import Reader.Status
import Reader.Table
/- What is proven, in one place, with the axioms used. -/
namespace Reader

/-- the program on the cartridge, with the real table, against the specification -/
theorem reader_correct (b : Bytes) : device groups b = Read b := device_eq_spec groups b

/-- The program answers with status 0 exactly when the bytes are the encoding of a well-formed message, and then its text is
the text of that message (there is only one: one_meaning). -/
theorem accepted_iff (b : Bytes) : (device groups b).1 = 0 ↔ ∃ m, WellFormed m ∧ encode m = b := by
  rw [reader_correct, Read, readText]
  cases h : parse b with
  | ok m => exact ⟨fun _ => ⟨m, (parse_iff b m).1 h⟩, fun _ => rfl⟩
  | error c =>
    constructor
    · intro h0; exact absurd (by rw [h]; exact congrArg _ h0) (parse_nz b)
    · rintro ⟨m, hm⟩
      have := (parse_iff b m).2 hm
      rw [h] at this; cases this

theorem accepted_text (m : Msg) (h : WellFormed m) : device groups (encode m) = (0, showMsg groups m) := by
  rw [reader_correct, Read, readText, parse_encode m h]

end Reader
#check @Reader.parse_iff
#check @Reader.parse_total
#check @Reader.one_meaning
#check @Reader.parse_encode
#check @Reader.device_eq_spec
#check @Reader.accepted_iff
#check @Reader.accepted_text
#check @Reader.dec_value
#print axioms Reader.parse_iff
#print axioms Reader.parse_total
#print axioms Reader.one_meaning
#print axioms Reader.parse_encode
#print axioms Reader.device_eq_spec
#print axioms Reader.reader_correct
#print axioms Reader.accepted_iff
#print axioms Reader.accepted_text
#print axioms Reader.dec_value
#print axioms Reader.dec_inj
