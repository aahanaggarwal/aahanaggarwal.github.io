import Std

namespace Sand2

/-- All fluid numerics execute in Lean. Float's basic arithmetic has Lean's
    IEEE-754 logical model; extraction uses corresponding Rust f64 operations.
    Molecular inventories and conserved energy remain exact integers. -/
@[always_inline, inline] def floatNat (n : Nat) : Float := n.toUInt64.toFloat

@[always_inline, inline] def floatInt (n : Int) : Float := if n < 0 then -(floatNat n.natAbs) else floatNat n.toNat

@[always_inline, inline] def floatAbs (x : Float) : Float := if x < 0 then -x else x

@[always_inline, inline] def floatMin (a b : Float) : Float := if a < b then a else b

@[always_inline, inline] def floatMax (a b : Float) : Float := if a < b then b else a

@[always_inline, inline] def finiteClamp (lo hi x : Float) : Float :=
  if x.isNaN || x.isInf then 0 else floatMax lo (floatMin hi x)

/-- The primitive performs the same total read without generic Nat bounds
    comparisons at every stencil access. Its logical default is exactly zero. -/
@[always_inline, inline] def floatAt (a : FloatArray) (i : Nat) : Float := a.get! i

theorem numerical_read_matches_total_option_read (a : FloatArray) (i : Nat) :
    floatAt a i = (a.get? i).getD 0 := by
  cases a with
  | mk data =>
    by_cases inside : i < data.size
    · simp [floatAt,FloatArray.get!,FloatArray.get?,FloatArray.get,FloatArray.size,inside] <;> rfl
    · simp [floatAt,FloatArray.get!,FloatArray.get?,FloatArray.size,inside] <;> rfl

@[always_inline, inline] def boolAt (a : Array Bool) (i : Nat) : Bool :=
  if h : i < a.size then a[i] else false

theorem numerical_mask_matches_total_option_read (a : Array Bool) (i : Nat) :
    boolAt a i = a[i]?.getD false := by
  simp only [boolAt,getElem?_def]
  split <;> rfl

def floats (n : Nat) (value : Float := 0) : FloatArray := Id.run do
  let mut a := FloatArray.emptyWithCapacity n
  for _ in [:n] do a := a.push value
  return a

def packPressureMask (active right left down up : Bool) : UInt8 :=
  (if active then 1 else 0)+(if right then 2 else 0)+(if left then 4 else 0)+
    (if down then 8 else 0)+(if up then 16 else 0)

theorem pressure_mask_encodes_all_five_flags (a r l d u : Bool) :
    ((packPressureMask a r l d u &&& 1) != 0) = a ∧
    ((packPressureMask a r l d u &&& 2) != 0) = r ∧
    ((packPressureMask a r l d u &&& 4) != 0) = l ∧
    ((packPressureMask a r l d u &&& 8) != 0) = d ∧
    ((packPressureMask a r l d u &&& 16) != 0) = u := by
  cases a <;> cases r <;> cases l <;> cases d <;> cases u <;> decide

@[always_inline, inline] def byteAt (a : ByteArray) (i : Nat) : UInt8 := a.get! i

theorem byte_read_matches_total_option_read (a : ByteArray) (i : Nat) :
    byteAt a i = a[i]?.getD 0 := by
  cases a with
  | mk data =>
    by_cases inside : i < data.size
    · simp only [byteAt,ByteArray.get!,ByteArray.size,getElem!_def,getElem?_def]
      simp [inside] <;> rfl
    · simp only [byteAt,ByteArray.get!,ByteArray.size,getElem!_def,getElem?_def]
      simp [inside] <;> rfl

def pressureMaskArray (width height : Nat) (unknown : Array Bool) : ByteArray :=
  ⟨Array.ofFn fun i : Fin (width*height) =>
    packPressureMask (boolAt unknown i)
      (i%width+1 < width && boolAt unknown (i+1))
      (i%width > 0 && boolAt unknown (i-1))
      (i/width+1 < height && boolAt unknown (i+width))
      (i/width > 0 && boolAt unknown (i-width))⟩

/-- Symmetric finite-volume pressure matrix. Right/down coefficients describe
    faces once. Diagonal terms also include Dirichlet free-surface faces.
    Unknown arrays use total reads, including for malformed scratch fields. -/
structure PressureSystem where
  width : Nat
  height : Nat
  unknown : Array Bool
  diagonal : FloatArray
  right : FloatArray
  down : FloatArray
  rhs : FloatArray
  mask : ByteArray := pressureMaskArray width height unknown
  mask_eq : mask = pressureMaskArray width height unknown

@[always_inline, inline] def pressureUnknown (s : PressureSystem) (i : Nat) : Bool := (byteAt s.mask i &&& 1) != 0

private theorem float_array_size_uset (a : FloatArray) (i : USize) (v : Float) (h : i.toNat < a.size) :
    (a.uset i v h).size = a.size := by
  cases a
  simp only [FloatArray.uset,FloatArray.size,Array.uset]
  exact Array.size_set h

private theorem usize_toNat_one : (1 : USize).toNat = 1 := by
  simp [USize.toNat_ofNat]

private theorem usize_sub_one_toNat {x : USize} (h : 0 < x.toNat) : (x - 1).toNat = x.toNat - 1 := by
  have hle : (1 : USize) <= x := USize.le_iff_toNat_le.mpr (by rw [usize_toNat_one]; omega)
  rw [USize.toNat_sub_of_le x 1 hle,usize_toNat_one]

private theorem usize_add_one_toNat {i nU : USize} (hi : i.toNat < nU.toNat) : (i + 1).toNat = i.toNat + 1 := by
  have hn : nU.toNat < 2 ^ System.Platform.numBits := nU.toBitVec.isLt
  rw [USize.toNat_add,usize_toNat_one,Nat.mod_eq_of_lt (by omega)]

private theorem usize_add_one_lt {i nU : USize} (h : i.toNat + 1 < nU.toNat) : (i + 1).toNat < nU.toNat := by
  rw [@usize_add_one_toNat i nU (by omega)]
  exact h

private theorem usize_sub_one_lt {i nU : USize} (hi : i.toNat < nU.toNat) (hpos : 0 < i.toNat) : (i - 1).toNat < nU.toNat := by
  rw [usize_sub_one_toNat hpos]
  omega

private theorem usize_add_w_lt {i wU nU : USize} (h : i.toNat + wU.toNat < nU.toNat) : (i + wU).toNat < nU.toNat := by
  have hn : nU.toNat < 2 ^ System.Platform.numBits := nU.toBitVec.isLt
  rw [USize.toNat_add,Nat.mod_eq_of_lt (by omega)]
  exact h

private theorem usize_sub_w_lt {i wU nU : USize} (hi : i.toNat < nU.toNat) (hge : wU.toNat <= i.toNat) : (i - wU).toNat < nU.toNat := by
  rw [USize.toNat_sub_of_le i wU (USize.le_iff_toNat_le.mpr hge)]
  omega

private theorem usize_inc_decreases {i nU : USize} (hi : i < nU) :
    nU.toNat - (i + 1).toNat < nU.toNat - i.toNat := by
  have hiN : i.toNat < nU.toNat := hi
  rw [usize_add_one_toNat hiN]
  omega

private def applyLoopU (mask : ByteArray) (diag right down x : FloatArray)
    (nU wU nM1 nMW : USize)
    (hm : mask.size = nU.toNat) (hd : diag.size = nU.toNat)
    (hr : right.size = nU.toNat) (hdo : down.size = nU.toNat)
    (hx : x.size = nU.toNat)
    (hn1 : nM1.toNat + 1 <= nU.toNat) (hnw : nMW.toNat + wU.toNat <= nU.toNat)
    (i : USize) (out : FloatArray) (hout : out.size = nU.toNat) : FloatArray :=
  if hi : i < nU then
    have hiN : i.toNat < nU.toNat := hi
    let m := mask.uget i (hm ▸ hiN)
    if (m &&& 1) != 0 then
      let v := diag.uget i (hd ▸ hiN)*x.uget i (hx ▸ hiN)
      let v := if (m &&& 2) != 0 then
          if hR : i < nM1 then
            v-right.uget i (hr ▸ hiN)*x.uget (i+1) (hx ▸ usize_add_one_lt (by have : i.toNat < nM1.toNat := hR; omega))
          else v
        else v
      let v := if (m &&& 4) != 0 then
          if hL : 0 < i then
            have hL' : (i-1).toNat < nU.toNat := usize_sub_one_lt hiN hL
            v-right.uget (i-1) (hr ▸ hL')*x.uget (i-1) (hx ▸ hL')
          else v
        else v
      let v := if (m &&& 8) != 0 then
          if hD : i < nMW then
            v-down.uget i (hdo ▸ hiN)*x.uget (i+wU) (hx ▸ usize_add_w_lt (by have : i.toNat < nMW.toNat := hD; omega))
          else v
        else v
      let v := if (m &&& 16) != 0 then
          if hU : wU <= i then
            have hU' : (i-wU).toNat < nU.toNat := usize_sub_w_lt hiN hU
            v-down.uget (i-wU) (hdo ▸ hU')*x.uget (i-wU) (hx ▸ hU')
          else v
        else v
      applyLoopU mask diag right down x nU wU nM1 nMW hm hd hr hdo hx hn1 hnw (i+1) (out.uset i v (hout ▸ hiN)) (by rw [float_array_size_uset,hout])
    else
      applyLoopU mask diag right down x nU wU nM1 nMW hm hd hr hdo hx hn1 hnw (i+1) out hout
  else out
termination_by nU.toNat - i.toNat
decreasing_by all_goals exact usize_inc_decreases hi

@[noinline] def pressureApplyInto (s : PressureSystem) (x out : FloatArray) : FloatArray :=
  let n := s.width*s.height
  let nU := n.toUSize
  let wU := s.width.toUSize
  if h : nU.toNat = n ∧ wU.toNat = s.width ∧ s.width <= n ∧ 1 <= n ∧
      s.mask.size = nU.toNat ∧ s.diagonal.size = nU.toNat ∧ s.right.size = nU.toNat ∧
      s.down.size = nU.toNat ∧ x.size = nU.toNat ∧ out.size = nU.toNat then
    let nM1 := nU-1
    let nMW := nU-wU
    have hn1 : nM1.toNat + 1 <= nU.toNat := by
      have : nM1.toNat = nU.toNat - 1 := usize_sub_one_toNat (by omega)
      omega
    have hnw : nMW.toNat + wU.toNat <= nU.toNat := by
      have : nMW.toNat = nU.toNat - wU.toNat := USize.toNat_sub_of_le nU wU (USize.le_iff_toNat_le.mpr (by omega))
      omega
    applyLoopU s.mask s.diagonal s.right s.down x nU wU nM1 nMW h.2.2.2.2.1 h.2.2.2.2.2.1
      h.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.2.1 hn1 hnw 0 out h.2.2.2.2.2.2.2.2.2
  else Id.run do
    let w := s.width
    let mut out := out
    for i in [:n] do
      let m := byteAt s.mask i
      if (m &&& 1) != 0 then
        let mut value := floatAt s.diagonal i*floatAt x i
        if (m &&& 2) != 0 then
          value := value-floatAt s.right i*floatAt x (i+1)
        if (m &&& 4) != 0 then
          value := value-floatAt s.right (i-1)*floatAt x (i-1)
        if (m &&& 8) != 0 then
          value := value-floatAt s.down i*floatAt x (i+w)
        if (m &&& 16) != 0 then
          value := value-floatAt s.down (i-w)*floatAt x (i-w)
        out := out.set! i value
    return out

@[noinline] def pressureApply (s : PressureSystem) (x : FloatArray) : FloatArray :=
  pressureApplyInto s x (floats (s.width*s.height))

private def pcgDotLoopU (mask : ByteArray) (a b : FloatArray) (nU : USize)
    (hm : mask.size = nU.toNat) (ha : a.size = nU.toNat) (hb : b.size = nU.toNat)
    (i : USize) (acc : Float) : Float :=
  if hi : i < nU then
    have hiN : i.toNat < nU.toNat := hi
    let acc' := if (mask.uget i (hm ▸ hiN) &&& 1) != 0 then acc+a.uget i (ha ▸ hiN)*b.uget i (hb ▸ hiN) else acc
    pcgDotLoopU mask a b nU hm ha hb (i+1) acc'
  else acc
termination_by nU.toNat - i.toNat
decreasing_by exact usize_inc_decreases hi

private def pcgDotLoop (mask : ByteArray) (a b : FloatArray) (n : Nat) : Nat → Float → Float
  | i, acc =>
    if i >= n then acc
    else
      let acc' := if (byteAt mask i &&& 1) != 0 then acc+floatAt a i*floatAt b i else acc
      pcgDotLoop mask a b n (i+1) acc'
termination_by i _ => n-i

def pressureDot (s : PressureSystem) (a b : FloatArray) : Float :=
  let n := s.width*s.height
  let nU := n.toUSize
  if h : nU.toNat = n ∧ s.mask.size = nU.toNat ∧ a.size = nU.toNat ∧ b.size = nU.toNat then
    pcgDotLoopU s.mask a b nU h.2.1 h.2.2.1 h.2.2.2 0 0
  else
    pcgDotLoop s.mask a b n 0 0

private def pcgMaxAbsLoop (mask : ByteArray) (a : FloatArray) (n : Nat) : Nat → Float → Float
  | i, acc =>
    if i >= n then acc
    else
      let acc' := if (byteAt mask i &&& 1) != 0 then floatMax acc (floatAbs (floatAt a i)) else acc
      pcgMaxAbsLoop mask a n (i+1) acc'
termination_by i _ => n-i

private def pcgMaxAbsAllLoop (a : FloatArray) (n : Nat) : Nat → Float → Float
  | i, acc =>
    if i >= n then acc
    else pcgMaxAbsAllLoop a n (i+1) (floatMax acc (floatAbs (floatAt a i)))
termination_by i _ => n-i

private def pcgCopyFloats (src : FloatArray) (n : Nat) : FloatArray := Id.run do
  let mut dst := FloatArray.emptyWithCapacity n
  for i in [:n] do dst := dst.push (floatAt src i)
  return dst

private def pcgUpdateXRLoop (mask : ByteArray) (alpha : Float) (d q : FloatArray) (n : Nat) :
    Nat → FloatArray → FloatArray → Float → FloatArray × FloatArray × Float
  | i, x, r, res =>
    if i >= n then (x, r, res)
    else if (byteAt mask i &&& 1) != 0 then
      let xi := floatAt x i+alpha*floatAt d i
      let ri := floatAt r i-alpha*floatAt q i
      pcgUpdateXRLoop mask alpha d q n (i+1) (x.set! i xi) (r.set! i ri) (floatMax res (floatAbs ri))
    else
      pcgUpdateXRLoop mask alpha d q n (i+1) x r res
termination_by i _ _ _ => n-i

private def pcgUpdateDirLoop (mask : ByteArray) (beta : Float) (z : FloatArray) (n : Nat) :
    Nat → FloatArray → FloatArray
  | i, d =>
    if i >= n then d
    else if (byteAt mask i &&& 1) != 0 then
      pcgUpdateDirLoop mask beta z n (i+1) (d.set! i (floatAt z i+beta*floatAt d i))
    else
      pcgUpdateDirLoop mask beta z n (i+1) d
termination_by i _ => n-i

private def pcgUpdateXRLoopU (mask : ByteArray) (alpha : Float) (d q : FloatArray) (nU : USize)
    (hm : mask.size = nU.toNat) (hd : d.size = nU.toNat) (hq : q.size = nU.toNat)
    (i : USize) (x r : FloatArray) (hx : x.size = nU.toNat) (hr : r.size = nU.toNat) (res : Float) :
    FloatArray × FloatArray × Float :=
  if hi : i < nU then
    have hiN : i.toNat < nU.toNat := hi
    if (mask.uget i (hm ▸ hiN) &&& 1) != 0 then
      let xi := x.uget i (hx ▸ hiN)+alpha*d.uget i (hd ▸ hiN)
      let ri := r.uget i (hr ▸ hiN)-alpha*q.uget i (hq ▸ hiN)
      pcgUpdateXRLoopU mask alpha d q nU hm hd hq (i+1)
        (x.uset i xi (hx ▸ hiN)) (r.uset i ri (hr ▸ hiN))
        (by rw [float_array_size_uset,hx]) (by rw [float_array_size_uset,hr])
        (floatMax res (floatAbs ri))
    else
      pcgUpdateXRLoopU mask alpha d q nU hm hd hq (i+1) x r hx hr res
  else (x, r, res)
termination_by nU.toNat - i.toNat
decreasing_by all_goals exact usize_inc_decreases hi

private def pcgUpdateXR (mask : ByteArray) (alpha : Float) (d q x r : FloatArray) (n : Nat) :
    FloatArray × FloatArray × Float :=
  let nU := n.toUSize
  if h : nU.toNat = n ∧ mask.size = nU.toNat ∧ d.size = nU.toNat ∧ q.size = nU.toNat ∧
      x.size = nU.toNat ∧ r.size = nU.toNat then
    pcgUpdateXRLoopU mask alpha d q nU h.2.1 h.2.2.1 h.2.2.2.1 0 x r h.2.2.2.2.1 h.2.2.2.2.2 0
  else
    pcgUpdateXRLoop mask alpha d q n 0 x r 0

private def pcgUpdateDirLoopU (mask : ByteArray) (beta : Float) (z : FloatArray) (nU : USize)
    (hm : mask.size = nU.toNat) (hz : z.size = nU.toNat)
    (i : USize) (d : FloatArray) (hd : d.size = nU.toNat) : FloatArray :=
  if hi : i < nU then
    have hiN : i.toNat < nU.toNat := hi
    if (mask.uget i (hm ▸ hiN) &&& 1) != 0 then
      let di := z.uget i (hz ▸ hiN)+beta*d.uget i (hd ▸ hiN)
      pcgUpdateDirLoopU mask beta z nU hm hz (i+1) (d.uset i di (hd ▸ hiN)) (by rw [float_array_size_uset,hd])
    else
      pcgUpdateDirLoopU mask beta z nU hm hz (i+1) d hd
  else d
termination_by nU.toNat - i.toNat
decreasing_by all_goals exact usize_inc_decreases hi

private def pcgUpdateDir (mask : ByteArray) (beta : Float) (z d : FloatArray) (n : Nat) : FloatArray :=
  let nU := n.toUSize
  if h : nU.toNat = n ∧ mask.size = nU.toNat ∧ z.size = nU.toNat ∧ d.size = nU.toNat then
    pcgUpdateDirLoopU mask beta z nU h.2.1 h.2.2.1 0 d h.2.2.2
  else
    pcgUpdateDirLoop mask beta z n 0 d

private def pcgInitResidualLoop (mask : ByteArray) (rhs applied : FloatArray) (n : Nat) :
    Nat → FloatArray → Float → FloatArray × Float
  | i, r, res =>
    if i >= n then (r, res)
    else if (byteAt mask i &&& 1) != 0 then
      let ri := floatAt rhs i-floatAt applied i
      pcgInitResidualLoop mask rhs applied n (i+1) (r.set! i ri) (floatMax res (floatAbs ri))
    else
      pcgInitResidualLoop mask rhs applied n (i+1) r res
termination_by i _ _ => n-i

def pressurePrecondition (s : PressureSystem) (r : FloatArray) : FloatArray := Id.run do
  let mut out := floats (s.width*s.height)
  for i in [:s.width*s.height] do
    if pressureUnknown s i then
      out := out.set! i (floatAt r i/floatMax 0.000000000001 (floatAt s.diagonal i))
  return out

/-- Modified incomplete LDL factorization for the symmetric five-point grid.
    The diagonal fallback keeps the numerical preconditioner positive even when
    cancellation or a difficult material interface spoils an incomplete pivot. -/
structure PressureFactorsData where
  inverse : FloatArray
  lRight : FloatArray
  lDown : FloatArray

@[noinline] def pressureFactorData (s : PressureSystem) : PressureFactorsData := Id.run do
  let n := s.width*s.height
  let w := s.width
  let mut inverse := floats n
  let mut lRight := floats n
  let mut lDown := floats n
  for i in [:n] do
    let m := byteAt s.mask i
    if (m &&& 1) == 0 then continue
    let original := floatAt s.diagonal i
    let mut pivot := original
    if (m &&& 4) != 0 then
      let left := floatAt s.right (i-1)
      let inv := floatAt inverse (i-1)
      let cross := if (byteAt s.mask (i-1) &&& 8) != 0 then floatAt s.down (i-1) else 0
      pivot := pivot-left*left*inv-left*cross*inv
    if (m &&& 16) != 0 then
      let up := floatAt s.down (i-w)
      let inv := floatAt inverse (i-w)
      let cross := if (byteAt s.mask (i-w) &&& 2) != 0 then floatAt s.right (i-w) else 0
      pivot := pivot-up*up*inv-up*cross*inv
    if pivot < 0.000000000001*original || pivot.isNaN || pivot.isInf then pivot := original
    let inv := 1/floatMax 0.000000000001 pivot
    inverse := inverse.set! i inv
    if (m &&& 2) != 0 then lRight := lRight.set! i (floatAt s.right i*inv)
    if (m &&& 8) != 0 then lDown := lDown.set! i (floatAt s.down i*inv)
  return {inverse,lRight,lDown}

@[noinline] def pressureFactors (s : PressureSystem) : FloatArray :=
  (pressureFactorData s).inverse

private def factorForwardU (mask : ByteArray) (lRight lDown r : FloatArray)
    (nU wU : USize)
    (hm : mask.size = nU.toNat) (hlr : lRight.size = nU.toNat)
    (hld : lDown.size = nU.toNat) (hr : r.size = nU.toNat)
    (i : USize) (res : FloatArray) (hres : res.size = nU.toNat) : FloatArray :=
  if hi : i < nU then
    have hiN : i.toNat < nU.toNat := hi
    let m := mask.uget i (hm ▸ hiN)
    if (m &&& 1) != 0 then
      let v := r.uget i (hr ▸ hiN)
      let v := if (m &&& 4) != 0 then
          if hL : 0 < i then
            have hL' : (i-1).toNat < nU.toNat := usize_sub_one_lt hiN hL
            v+lRight.uget (i-1) (hlr ▸ hL')*res.uget (i-1) (hres ▸ hL')
          else v
        else v
      let v := if (m &&& 16) != 0 then
          if hU : wU <= i then
            have hU' : (i-wU).toNat < nU.toNat := usize_sub_w_lt hiN hU
            v+lDown.uget (i-wU) (hld ▸ hU')*res.uget (i-wU) (hres ▸ hU')
          else v
        else v
      factorForwardU mask lRight lDown r nU wU hm hlr hld hr (i+1) (res.uset i v (hres ▸ hiN)) (by rw [float_array_size_uset,hres])
    else
      factorForwardU mask lRight lDown r nU wU hm hlr hld hr (i+1) res hres
  else res
termination_by nU.toNat - i.toNat
decreasing_by all_goals exact usize_inc_decreases hi

private def factorBackwardU (mask : ByteArray) (right down inverse : FloatArray)
    (nU wU nM1 nMW : USize)
    (hm : mask.size = nU.toNat) (hr : right.size = nU.toNat)
    (hd : down.size = nU.toNat) (hinv : inverse.size = nU.toNat)
    (hn1 : nM1.toNat + 1 <= nU.toNat) (hnw : nMW.toNat + wU.toNat <= nU.toNat)
    (rem : USize) (res : FloatArray) (hres : res.size = nU.toNat) : FloatArray :=
  if hrem : 0 < rem then
    if hle : rem <= nU then
      let i := rem-1
      have hiN : i.toNat < nU.toNat := by
        have h1 : i.toNat = rem.toNat - 1 := usize_sub_one_toNat hrem
        have h2 : rem.toNat <= nU.toNat := hle
        omega
      let m := mask.uget i (hm ▸ hiN)
      if (m &&& 1) != 0 then
        let v := res.uget i (hres ▸ hiN)
        let v := if (m &&& 2) != 0 then
            if hR : i < nM1 then
              v+right.uget i (hr ▸ hiN)*res.uget (i+1) (hres ▸ usize_add_one_lt (by have : i.toNat < nM1.toNat := hR; omega))
            else v
          else v
        let v := if (m &&& 8) != 0 then
            if hD : i < nMW then
              v+down.uget i (hd ▸ hiN)*res.uget (i+wU) (hres ▸ usize_add_w_lt (by have : i.toNat < nMW.toNat := hD; omega))
            else v
          else v
        factorBackwardU mask right down inverse nU wU nM1 nMW hm hr hd hinv hn1 hnw i (res.uset i (v*inverse.uget i (hinv ▸ hiN)) (hres ▸ hiN)) (by rw [float_array_size_uset,hres])
      else
        factorBackwardU mask right down inverse nU wU nM1 nMW hm hr hd hinv hn1 hnw i res hres
    else res
  else res
termination_by rem.toNat
decreasing_by
  all_goals
    have h1 : (rem - 1).toNat = rem.toNat - 1 := usize_sub_one_toNat hrem
    have h2 : 0 < rem.toNat := hrem
    omega

@[noinline] def pressureFactorApplyInto (s : PressureSystem) (factors : PressureFactorsData) (r out : FloatArray) : FloatArray :=
  let n := s.width*s.height
  let nU := n.toUSize
  let wU := s.width.toUSize
  if h : nU.toNat = n ∧ wU.toNat = s.width ∧ s.width <= n ∧ 1 <= n ∧
      s.mask.size = nU.toNat ∧ s.right.size = nU.toNat ∧ s.down.size = nU.toNat ∧
      factors.inverse.size = nU.toNat ∧ factors.lRight.size = nU.toNat ∧ factors.lDown.size = nU.toNat ∧
      r.size = nU.toNat ∧ out.size = nU.toNat then
    let nM1 := nU-1
    let nMW := nU-wU
    have hn1 : nM1.toNat + 1 <= nU.toNat := by
      have : nM1.toNat = nU.toNat - 1 := usize_sub_one_toNat (by omega)
      omega
    have hnw : nMW.toNat + wU.toNat <= nU.toNat := by
      have : nMW.toNat = nU.toNat - wU.toNat := USize.toNat_sub_of_le nU wU (USize.le_iff_toNat_le.mpr (by omega))
      omega
    let fwd := factorForwardU s.mask factors.lRight factors.lDown r nU wU
      h.2.2.2.2.1 h.2.2.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.2.2.2.1 0 out h.2.2.2.2.2.2.2.2.2.2.2
    if hfwd : fwd.size = nU.toNat then
      factorBackwardU s.mask s.right s.down factors.inverse nU wU nM1 nMW
        h.2.2.2.2.1 h.2.2.2.2.2.1 h.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.1 hn1 hnw nU fwd hfwd
    else fwd
  else Id.run do
    let w := s.width
    let mut result := out
    for i in [:n] do
      let m := byteAt s.mask i
      if (m &&& 1) == 0 then continue
      let mut value := floatAt r i
      if (m &&& 4) != 0 then
        value := value+floatAt factors.lRight (i-1)*floatAt result (i-1)
      if (m &&& 16) != 0 then
        value := value+floatAt factors.lDown (i-w)*floatAt result (i-w)
      result := result.set! i value
    for k in [:n] do
      let i := n-1-k
      let m := byteAt s.mask i
      if (m &&& 1) == 0 then continue
      let mut value := floatAt result i
      if (m &&& 2) != 0 then
        value := value+floatAt s.right i*floatAt result (i+1)
      if (m &&& 8) != 0 then
        value := value+floatAt s.down i*floatAt result (i+w)
      result := result.set! i (value*floatAt factors.inverse i)
    return result

@[noinline] def pressureFactorApply (s : PressureSystem) (inverse r : FloatArray) : FloatArray := Id.run do
  let n := s.width*s.height
  let mut lRight := floats n
  let mut lDown := floats n
  for i in [:n] do
    let m := byteAt s.mask i
    if (m &&& 1) == 0 then continue
    let inv := floatAt inverse i
    if (m &&& 2) != 0 then lRight := lRight.set! i (floatAt s.right i*inv)
    if (m &&& 8) != 0 then lDown := lDown.set! i (floatAt s.down i*inv)
  return pressureFactorApplyInto s {inverse,lRight,lDown} r (floats n)

structure PressureSolution where
  values : FloatArray
  iterations : Nat
  residual : Float

/-- Incomplete-factor preconditioned conjugate gradients with in-place scratch
    vectors, optional warm start and precomputed factors. -/
@[noinline] def pressureSolvePrepared (s : PressureSystem) (factors : PressureFactorsData) (x0 : FloatArray)
    (warmStart : Bool) (limit : Nat := 96) (tolerance : Float := 0.0000000001) : PressureSolution := Id.run do
  let n := s.width*s.height
  let mut x := if warmStart then pcgCopyFloats x0 n else floats n
  let mut q := floats n
  let mut r := floats n
  let mut residual := (0 : Float)
  if warmStart then
    q := pressureApplyInto s x q
    let (r0, res0) := pcgInitResidualLoop s.mask s.rhs q n 0 r 0
    r := r0
    residual := res0
  else
    r := pcgCopyFloats s.rhs n
    residual := pcgMaxAbsAllLoop r n 0 0
  if residual <= tolerance then return ⟨x,0,residual⟩
  let mut z := pressureFactorApplyInto s factors r (floats n)
  let mut direction := pcgCopyFloats z n
  let mut rz := pressureDot s r z
  let mut iterations := 0
  for k in [:limit] do
    if residual <= tolerance then break
    q := pressureApplyInto s direction q
    let denominator := pressureDot s direction q
    if denominator <= 0.000000000000000000000000000001 then break
    let alpha := rz/denominator
    if alpha.isNaN || alpha.isInf then break
    let (x', r', res') := pcgUpdateXR s.mask alpha direction q x r n
    x := x'
    r := r'
    residual := res'
    iterations := k+1
    if residual <= tolerance then break
    z := pressureFactorApplyInto s factors r z
    let next := pressureDot s r z
    let beta := next/rz
    if beta.isNaN || beta.isInf then break
    direction := pcgUpdateDir s.mask beta z direction n
    rz := next
  return ⟨x,iterations,residual⟩

/-- Incomplete-factor preconditioned conjugate gradients, with an explicit work limit
    and residual. Accuracy is checked numerically; no convergence claim is made
    for arbitrary floating-point input matrices. -/
@[noinline] def pressureSolve (s : PressureSystem) (limit : Nat := 96)
    (tolerance : Float := 0.0000000001) : PressureSolution :=
  let n := s.width*s.height
  let residual := pcgMaxAbsAllLoop s.rhs n 0 0
  if residual <= tolerance then ⟨floats n,0,residual⟩
  else pressureSolvePrepared s (pressureFactorData s) FloatArray.empty false limit tolerance

def pressureRhsMagnitude (s : PressureSystem) : Float :=
  pcgMaxAbsLoop s.mask s.rhs (s.width*s.height) 0 0

@[noinline] def pressureResidual (s : PressureSystem) (x : FloatArray) : Float := Id.run do
  let applied := pressureApply s x
  let mut result := (0 : Float)
  for i in [:s.width*s.height] do
    if pressureUnknown s i then
      result := floatMax result (floatAbs (floatAt applied i-floatAt s.rhs i))
  return result

private def complementarityFromAppliedLoop (mask : ByteArray) (rhs lower x applied : FloatArray) (n : Nat) :
    Nat → Float → Float
  | i, acc =>
    if i >= n then acc
    else if (byteAt mask i &&& 1) != 0 then
      let value := floatAt x i
      let gradient := floatAt applied i-floatAt rhs i
      let lo := floatAt lower i
      let equation := if value <= lo+0.00000001 then floatMax 0 (-gradient) else floatAbs gradient
      complementarityFromAppliedLoop mask rhs lower x applied n (i+1) (floatMax acc (floatMax (floatMax 0 (lo-value)) equation))
    else
      complementarityFromAppliedLoop mask rhs lower x applied n (i+1) acc
termination_by i _ => n-i

/-- Complementarity residual for a pressure lower bound. A cell at its bound
    may expand into a void; a cell above it obeys the pressure equation. -/
def pressureComplementarityResidual (s : PressureSystem) (lower x : FloatArray) : Float :=
  let applied := pressureApply s x
  complementarityFromAppliedLoop s.mask s.rhs lower x applied (s.width*s.height) 0 0

/-- Primal-dual active-set pressure solve. Fixing a cavitated cell at its bound
    removes its face couplings from the free system. Releasing a cell uses the sign of
    its pressure-equation gradient. The caller checks the final residual. -/
@[noinline] def boundedPressureSolve (s : PressureSystem) (lower : FloatArray) : PressureSolution := Id.run do
  let n := s.width*s.height
  let w := s.width
  let h := s.height
  let tolerance := 0.000000001*floatMax 1 (pressureRhsMagnitude s)
  let mut solution := pressureSolve s 192 tolerance
  let mut totalIterations := solution.iterations
  let mut applied := pressureApplyInto s solution.values (floats n)
  let mut compRes := complementarityFromAppliedLoop s.mask s.rhs lower solution.values applied n 0 0
  for _ in [:8] do
    if compRes <= tolerance then break
    let mut unknown := s.unknown
    for i in [:n] do
      if pressureUnknown s i then
        let gradient := floatAt applied i-floatAt s.rhs i
        if floatAt solution.values i-gradient/floatMax 0.000000000001 (floatAt s.diagonal i) <= floatAt lower i then
          unknown := unknown.set! i false
    let mut right := s.right
    let mut down := s.down
    let mut rhs := s.rhs
    for y in [:h] do
      let row := y*w
      for x in [:w] do
        let i := row+x
        if !boolAt unknown i then rhs := rhs.set! i 0
        else
          let mut fixed := (0 : Float)
          if x > 0 && !boolAt unknown (i-1) then fixed := fixed+floatAt s.right (i-1)*floatAt lower (i-1)
          if x+1 < w && !boolAt unknown (i+1) then fixed := fixed+floatAt s.right i*floatAt lower (i+1)
          if y > 0 && !boolAt unknown (i-w) then fixed := fixed+floatAt s.down (i-w)*floatAt lower (i-w)
          if y+1 < h && !boolAt unknown (i+w) then fixed := fixed+floatAt s.down i*floatAt lower (i+w)
          rhs := rhs.set! i (floatAt rhs i+fixed)
        if !boolAt unknown i || (x+1 < w && !boolAt unknown (i+1)) then right := right.set! i 0
        if !boolAt unknown i || (y+1 < h && !boolAt unknown (i+w)) then down := down.set! i 0
    let free : PressureSystem := {
      width := w
      height := h
      unknown := unknown
      diagonal := s.diagonal
      right := right
      down := down
      rhs := rhs
      mask_eq := rfl}
    solution := pressureSolve free 192 tolerance
    let mut values := solution.values
    for i in [:n] do
      if pressureUnknown s i && !boolAt unknown i then values := values.set! i (floatAt lower i)
    solution := {solution with values := values}
    totalIterations := totalIterations+solution.iterations
    applied := pressureApplyInto s solution.values applied
    compRes := complementarityFromAppliedLoop s.mask s.rhs lower solution.values applied n 0 0
  return {solution with
    iterations := totalIterations
    residual := compRes}

def nonnegativePressureSolve (s : PressureSystem) : PressureSolution :=
  boundedPressureSolve s (floats (s.width*s.height))

end Sand2
