import Reader.ParseProof
/- A refusal never carries the status 0. -/
namespace Reader

theorem nz_bind {α β : Type} {x : Except Nat α} {f : α → Except Nat β} (h : x ≠ .error 0) (g : ∀ a, f a ≠ .error 0) :
    (x >>= f) ≠ .error 0 := by
  cases x with
  | error e => intro h'; exact h (by simpa [bind, Except.bind] using h')
  | ok a => exact g a

theorem nz_ok {α : Type} (a : α) : (Except.ok a : Except Nat α) ≠ .error 0 := nofun
theorem nz_pure {α : Type} (a : α) : (pure a : Except Nat α) ≠ .error 0 := nofun
theorem nz_err {α : Type} (n : Nat) : (Except.error (n+1) : Except Nat α) ≠ .error 0 := by simp

theorem byte_nz (b) : byte b ≠ .error 0 := by unfold byte; split <;> simp
theorem take_nz (n b) : take n b ≠ .error 0 := by unfold take; split <;> simp
theorem compact_nz (b) : compact b ≠ .error 0 := by
  unfold compact
  repeat' first | split | exact nz_ok _ | exact nz_err _ | exact byte_nz _ | (refine nz_bind ?_ (fun _ => ?_)) | simp
theorem rep_nz {α : Type} (p : Bytes → Res α) (h : ∀ b, p b ≠ .error 0) : ∀ n b, rep p n b ≠ .error 0
  | 0, _ => nz_ok _
  | n+1, b => nz_bind (h b) (fun _ => nz_bind (rep_nz p h n _) (fun _ => nz_ok _))

macro "nz" : tactic => `(tactic| repeat' first
  | exact nz_ok _ | exact nz_pure _ | exact nz_err _ | exact byte_nz _ | exact take_nz _ _ | exact compact_nz _
  | exact rep_nz _ (fun _ => take_nz _ _) _ _ | assumption
  | (refine nz_bind ?_ (fun _ => ?_)) | split)

theorem ixP_nz (b) : ixP b ≠ .error 0 := by unfold ixP; nz
theorem tabP_nz (b) : tabP b ≠ .error 0 := by unfold tabP; nz
theorem optP_nz (c w b) : optP c w b ≠ .error 0 := by unfold optP; nz
theorem endP_nz {α : Type} (m : α) (b) : endP m b ≠ .error 0 := by unfold endP; nz
theorem ixsV1_nz : ∀ n h b, ixsV1 n h b ≠ .error 0
  | 0, _, _ => by unfold ixsV1; nz
  | n+1, h, b => by
    unfold ixsV1
    repeat' first | exact ixsV1_nz _ _ _ | exact nz_ok _ | exact byte_nz _ | exact take_nz _ _ | (refine nz_bind ?_ (fun _ => ?_))
theorem bodyP_nz (b) : bodyP b ≠ .error 0 := by
  unfold bodyP
  repeat' first | exact byte_nz _ | exact compact_nz _ | exact take_nz _ _ | exact nz_ok _ | exact rep_nz _ ixP_nz _ _ | exact rep_nz _ (fun _ => take_nz _ _) _ _ | (refine nz_bind ?_ (fun _ => ?_))
theorem v1P_nz (b) : v1P b ≠ .error 0 := by
  unfold v1P
  repeat' first | exact optP_nz _ _ _ | exact ixsV1_nz _ _ _ | exact nz_ok _ | exact nz_err _ | exact byte_nz _ | exact take_nz _ _ | exact rep_nz _ (fun _ => take_nz _ _) _ _ | (refine nz_bind ?_ (fun _ => ?_)) | split
theorem decode_nz (b) : decode b ≠ .error 0 := by
  unfold decode
  repeat' first | exact bodyP_nz _ | exact v1P_nz _ | exact endP_nz _ _ | exact rep_nz _ tabP_nz _ _ | exact nz_ok _ | exact nz_err _ | exact byte_nz _ | exact compact_nz _ | (refine nz_bind ?_ (fun _ => ?_)) | split
theorem checkIxs_nz (a b) : ∀ l, checkIxs a b l ≠ .error 0
  | [] => nz_ok _
  | i :: l => by
    unfold checkIxs checkIx
    repeat' first | exact checkIxs_nz a b l | exact nz_ok _ | exact nz_err _ | (refine nz_bind ?_ (fun _ => ?_)) | split
    all_goals simp_all
theorem check_nz (m) : check m ≠ .error 0 := by
  unfold check
  repeat' first | exact checkIxs_nz _ _ _ | exact nz_err _ | split
theorem parse_nz (b) : parse b ≠ .error 0 := by
  unfold parse
  repeat' first | exact decode_nz _ | exact check_nz _ | exact nz_ok _ | exact nz_err _ | (refine nz_bind ?_ (fun _ => ?_)) | split

end Reader
