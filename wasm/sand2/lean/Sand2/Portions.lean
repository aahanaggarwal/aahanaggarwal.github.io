import Sand2.Conservative

namespace Sand2.Chemistry

/-- A transported portion carries an exact molecular partition certificate.
    This common abstraction supports gas diffusion, liquid advection and
    dissolution without separate unproved inventory arithmetic. -/
structure Portion (whole : Mixture) where
  moved : Mixture
  remaining : Mixture
  partition : add remaining moved = whole

theorem mixture_zero_add (m : Mixture) : add {} m = m := by
  apply Mixture.ext <;> simp [add]

theorem mixture_add_zero (m : Mixture) : add m {} = m := by
  apply Mixture.ext <;> simp [add]

theorem gas_partition_recombines (m : Mixture) (d : Nat) (v : Bool) :
    add (sub m (gasPart m d v)) (gasPart m d v) = m := by
  have h := gas_transfer_conserves_molecules m {} d v
  simpa only [transferGas,mixture_zero_add,mixture_add_zero] using h

theorem requested_partition_recombines (m request : Mixture) :
    add (sub m (takeFrom m request)) (takeFrom m request) = m := by
  apply Mixture.ext <;> simp only [add,sub,takeFrom] <;> omega

def requestedPortion (m request : Mixture) : Portion m :=
  ⟨takeFrom m request,sub m (takeFrom m request),requested_partition_recombines m request⟩

def partialGasPortion (m : Mixture) (d availableWater : Nat) : Portion m :=
  requestedPortion m {gasPart m d false with water := availableWater/max 1 d}

def partialGasPortionFast (m : Mixture) (d availableWater : Nat) : Portion m :=
  let d := max 1 d
  let water := if availableWater == 0 || m.water == 0 then 0 else min m.water (availableWater/d)
  let oxygen := if m.oxygen == 0 then 0 else m.oxygen/d
  let nitrogen := if m.nitrogen == 0 then 0 else m.nitrogen/d
  let carbonDioxide := if m.carbonDioxide == 0 then 0 else m.carbonDioxide/d
  let hydrogen := if m.hydrogen == 0 then 0 else m.hydrogen/d
  let methane := if m.methane == 0 then 0 else m.methane/d
  let carbonMonoxide := if m.carbonMonoxide == 0 then 0 else m.carbonMonoxide/d
  ⟨{water,oxygen,nitrogen,carbonDioxide,hydrogen,methane,carbonMonoxide},
   {m with water := m.water-water,oxygen := m.oxygen-oxygen,nitrogen := m.nitrogen-nitrogen,
           carbonDioxide := m.carbonDioxide-carbonDioxide,hydrogen := m.hydrogen-hydrogen,
           methane := m.methane-methane,carbonMonoxide := m.carbonMonoxide-carbonMonoxide},
   by
     have divLe : ∀ x : Nat, (if x == 0 then 0 else x/d) <= x := fun x => by
       split; exact Nat.zero_le _; exact Nat.div_le_self _ _
     have watLe : water <= m.water := by
       dsimp only [water]; split; exact Nat.zero_le _; exact Nat.min_le_left _ _
     apply Mixture.ext <;> simp only [add,Nat.add_zero] <;>
       first | rfl | exact Nat.sub_add_cancel watLe | exact Nat.sub_add_cancel (divLe _)⟩

private theorem partial_gas_portion_fast_matches (m : Mixture) (d availableWater : Nat) :
    partialGasPortionFast m d availableWater = partialGasPortion m d availableWater := by
  have divEq : ∀ x : Nat, (if x == 0 then 0 else x/max 1 d) = min x (x/max 1 d) := by
    intro x
    have le := Nat.div_le_self x (max 1 d)
    by_cases h : x = 0 <;> simp [h] <;> omega
  have watEq : (if availableWater == 0 || m.water == 0 then 0 else min m.water (availableWater/max 1 d)) =
      min m.water (availableWater/max 1 d) := by
    by_cases ha : availableWater = 0
    · simp [ha]
    · by_cases hw : m.water = 0 <;> simp [ha,hw]
  cases h1 : partialGasPortionFast m d availableWater with
  | mk m1 r1 p1 =>
    cases h2 : partialGasPortion m d availableWater with
    | mk m2 r2 p2 =>
      have hm : m1 = m2 := by
        have hm1 : m1 = (partialGasPortionFast m d availableWater).moved := by rw [h1]
        have hm2 : m2 = (partialGasPortion m d availableWater).moved := by rw [h2]
        rw [hm1,hm2]
        apply Mixture.ext <;> simp only [partialGasPortionFast,partialGasPortion,requestedPortion,takeFrom,gasPart,divEq,watEq,Nat.min_zero]
      have hr : r1 = r2 := by
        have hr1 : r1 = (partialGasPortionFast m d availableWater).remaining := by rw [h1]
        have hr2 : r2 = (partialGasPortion m d availableWater).remaining := by rw [h2]
        rw [hr1,hr2]
        apply Mixture.ext <;> simp only [partialGasPortionFast,partialGasPortion,requestedPortion,sub,takeFrom,gasPart,divEq,watEq,Nat.min_zero,Nat.sub_zero]
      subst hm; subst hr; rfl

@[csimp] theorem compile_partial_gas_portion_fast : partialGasPortion = partialGasPortionFast := by
  funext m d availableWater
  exact (partial_gas_portion_fast_matches m d availableWater).symm

def emptyPortion (m : Mixture) : Portion m := ⟨{},m,mixture_add_zero m⟩

theorem transported_water_is_available_water (m : Mixture) (d available : Nat) :
    (partialGasPortion m d available).moved.water = min m.water (available/max 1 d) := rfl

theorem gas_transport_cannot_overdraw_vapor (m : Mixture) (d available : Nat) :
    (partialGasPortion m d available).moved.water <= available := by
  rw [transported_water_is_available_water]
  exact Nat.le_trans (Nat.min_le_right _ _) (Nat.div_le_self _ _)

def gasPortion (m : Mixture) (d : Nat) (v : Bool) : Portion m :=
  ⟨gasPart m d v,sub m (gasPart m d v),gas_partition_recombines m d v⟩

def bulkPortion (m : Mixture) (d : Nat) : Portion m :=
  ⟨part m d,sub m (part m d),partition_recombines m d⟩

def exchangePortions (a b : Mixture) (pa : Portion a) (pb : Portion b) : Mixture × Mixture :=
  (add pa.remaining pb.moved,add pb.remaining pa.moved)

theorem mixture_rearrange (a b c d : Mixture) : add (add a b) (add c d) = add (add a d) (add c b) := by
  apply Mixture.ext <;> simp [add] <;> omega

theorem identical_portions_are_stationary (m : Mixture) (p : Portion m) :
    exchangePortions m m p p = (m,m) := by
  change (add p.remaining p.moved,add p.remaining p.moved) = (m,m)
  rw [p.partition]

theorem portion_exchange_conserves_every_molecule (a b : Mixture) (pa : Portion a) (pb : Portion b) :
    add (exchangePortions a b pa pb).1 (exchangePortions a b pa pb).2 = add a b := by
  unfold exchangePortions
  rw [mixture_rearrange,pa.partition,pb.partition]

theorem portion_exchange_conserves_every_element (a b : Mixture) (pa : Portion a) (pb : Portion b) :
    atomAdd (atoms (exchangePortions a b pa pb).1) (atoms (exchangePortions a b pa pb).2) = atomAdd (atoms a) (atoms b) := by
  rw [← mixture_add_atoms,portion_exchange_conserves_every_molecule,mixture_add_atoms]

theorem portion_exchange_conserves_mass (a b : Mixture) (pa : Portion a) (pb : Portion b) :
    mass (exchangePortions a b pa pb).1+mass (exchangePortions a b pa pb).2 = mass a+mass b := by
  rw [← mixture_add_mass,portion_exchange_conserves_every_molecule,mixture_add_mass]

end Sand2.Chemistry

namespace Sand2
open Chemistry

/-- The energy and momentum of both opposing packets travel together. The
    total remains exact even when packets have unequal composition or mass. -/
def portionEdit (a b : Particle) (pa : Portion a.matter) (pb : Portion b.matter)
    (ea eb xa xb ya yb : Int) : PairEdit a b :=
  let result := exchangePortions a.matter b.matter pa pb
  let outA := replaceMatter a result.1
  let outB := replaceMatter b result.2
  ⟨{outA with energy := a.energy-ea+eb,px := a.px-xa+xb,py := a.py-ya+yb},
   {outB with energy := b.energy-eb+ea,px := b.px-xb+xa,py := b.py-yb+ya},
   portion_exchange_conserves_every_element a.matter b.matter pa pb,by dsimp; omega⟩

theorem portion_exchange_conserves_x_momentum (a b : Particle) (pa : Portion a.matter) (pb : Portion b.matter)
    (ea eb xa xb ya yb : Int) :
    (portionEdit a b pa pb ea eb xa xb ya yb).first.px+
    (portionEdit a b pa pb ea eb xa xb ya yb).second.px = a.px+b.px := by
  dsimp [portionEdit]; omega

theorem portion_exchange_conserves_y_momentum (a b : Particle) (pa : Portion a.matter) (pb : Portion b.matter)
    (ea eb xa xb ya yb : Int) :
    (portionEdit a b pa pb ea eb xa xb ya yb).first.py+
    (portionEdit a b pa pb ea eb xa xb ya yb).second.py = a.py+b.py := by
  dsimp [portionEdit]; omega


theorem dry_capacity_additive (a b : Mixture) : dryCapacity (add a b) = dryCapacity a+dryCapacity b := by
  simp [dryCapacity,gasCv,add,Int.natCast_add]
  omega

theorem dry_mass_additive (a b : Mixture) : nonWaterCondensedMass (add a b) = nonWaterCondensedMass a+nonWaterCondensedMass b := by
  simp [nonWaterCondensedMass,add]
  omega

theorem exchange_cached_mass (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.mass-outP.mass+inP.mass = Chemistry.mass (add portion.remaining inP.matter) := by
  have partition := congrArg Chemistry.mass portion.partition
  simp only [mixture_add_mass] at partition ⊢
  rw [a.mass_eq,outP.mass_eq,inP.mass_eq,outSame]
  omega

theorem exchange_cached_chemical (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.chemical-outP.chemical+inP.chemical = chemicalEnergy (add portion.remaining inP.matter) := by
  have partition := congrArg chemicalEnergy portion.partition
  simp only [chemical_energy_additive] at partition ⊢
  rw [a.chemical_eq,outP.chemical_eq,inP.chemical_eq,outSame]
  omega

theorem exchange_cached_capacity (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.capacity-outP.capacity+inP.capacity = dryCapacity (add portion.remaining inP.matter) := by
  have partition := congrArg dryCapacity portion.partition
  simp only [dry_capacity_additive] at partition ⊢
  rw [a.capacity_eq,outP.capacity_eq,inP.capacity_eq,outSame]
  omega

theorem exchange_cached_dry_mass (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.dryMass-outP.dryMass+inP.dryMass = nonWaterCondensedMass (add portion.remaining inP.matter) := by
  have partition := congrArg nonWaterCondensedMass portion.partition
  simp only [dry_mass_additive] at partition ⊢
  rw [a.dryMass_eq,outP.dryMass_eq,inP.dryMass_eq,outSame]
  omega

def replaceExchangedMatter (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) : Particle :=
  {a with
    matter := add portion.remaining inP.matter
    mass := a.mass-outP.mass+inP.mass
    mass_eq := exchange_cached_mass a outP inP portion outSame
    chemical := a.chemical-outP.chemical+inP.chemical
    chemical_eq := exchange_cached_chemical a outP inP portion outSame
    capacity := a.capacity-outP.capacity+inP.capacity
    capacity_eq := exchange_cached_capacity a outP inP portion outSame
    dryMass := a.dryMass-outP.dryMass+inP.dryMass
    dryMass_eq := exchange_cached_dry_mass a outP inP portion outSame }

theorem exchanged_cache_matches_full_replacement (a outP inP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    replaceExchangedMatter a outP inP portion outSame = replaceMatter a (add portion.remaining inP.matter) := by
  simp only [replaceExchangedMatter,exchange_cached_mass a outP inP portion outSame,exchange_cached_chemical a outP inP portion outSame,exchange_cached_capacity a outP inP portion outSame,exchange_cached_dry_mass a outP inP portion outSame]
  rfl

def portionEditCached (a b qa qb : Particle) (pa : Portion a.matter) (pb : Portion b.matter)
    (sameA : qa.matter = pa.moved) (sameB : qb.matter = pb.moved) : PairEdit a b :=
  let outA := replaceExchangedMatter a qa qb pa sameA
  let outB := replaceExchangedMatter b qb qa pb sameB
  ⟨{outA with energy := a.energy-qa.energy+qb.energy,px := a.px-qa.px+qb.px,py := a.py-qa.py+qb.py},
   {outB with energy := b.energy-qb.energy+qa.energy,px := b.px-qb.px+qa.px,py := b.py-qb.py+qa.py},
   by simpa only [outA,outB,replaceExchangedMatter,sameA,sameB,exchangePortions] using portion_exchange_conserves_every_element a.matter b.matter pa pb,
   by dsimp; omega⟩

theorem cached_portion_edit_matches_reference (a b qa qb : Particle) (pa : Portion a.matter) (pb : Portion b.matter)
    (sameA : qa.matter = pa.moved) (sameB : qb.matter = pb.moved) :
    portionEditCached a b qa qb pa pb sameA sameB =
      portionEdit a b pa pb qa.energy qb.energy qa.px qb.px qa.py qb.py := by
  simp only [portionEditCached,exchanged_cache_matches_full_replacement,portionEdit,exchangePortions,sameA,sameB]

private theorem remaining_cached_mass (a outP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.mass-outP.mass = Chemistry.mass portion.remaining := by
  have h := exchange_cached_mass a outP (makeParticle {} 0) portion outSame
  have m0 : (makeParticle {} 0).mass = 0 := rfl
  have mM : (makeParticle {} 0).matter = {} := rfl
  rw [m0,mM,Nat.add_zero,mixture_add_zero] at h
  exact h

private theorem remaining_cached_chemical (a outP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.chemical-outP.chemical = chemicalEnergy portion.remaining := by
  have h := exchange_cached_chemical a outP (makeParticle {} 0) portion outSame
  have c0 : (makeParticle {} 0).chemical = 0 := rfl
  have mM : (makeParticle {} 0).matter = {} := rfl
  rw [c0,mM,Int.add_zero,mixture_add_zero] at h
  exact h

private theorem remaining_cached_capacity (a outP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.capacity-outP.capacity = dryCapacity portion.remaining := by
  have h := exchange_cached_capacity a outP (makeParticle {} 0) portion outSame
  have c0 : (makeParticle {} 0).capacity = 0 := rfl
  have mM : (makeParticle {} 0).matter = {} := rfl
  rw [c0,mM,Int.add_zero,mixture_add_zero] at h
  exact h

private theorem remaining_cached_dry_mass (a outP : Particle) (portion : Portion a.matter)
    (outSame : outP.matter = portion.moved) :
    a.dryMass-outP.dryMass = nonWaterCondensedMass portion.remaining := by
  have h := exchange_cached_dry_mass a outP (makeParticle {} 0) portion outSame
  have d0 : (makeParticle {} 0).dryMass = 0 := rfl
  have mM : (makeParticle {} 0).matter = {} := rfl
  rw [d0,mM,Nat.add_zero,mixture_add_zero] at h
  exact h

private theorem receive_cached_mass (b inP : Particle) :
    b.mass+inP.mass = Chemistry.mass (add b.matter inP.matter) := by
  rw [mixture_add_mass,b.mass_eq,inP.mass_eq]

private theorem receive_cached_chemical (b inP : Particle) :
    b.chemical+inP.chemical = chemicalEnergy (add b.matter inP.matter) := by
  rw [chemical_energy_additive,b.chemical_eq,inP.chemical_eq]

private theorem receive_cached_capacity (b inP : Particle) :
    b.capacity+inP.capacity = dryCapacity (add b.matter inP.matter) := by
  rw [dry_capacity_additive,b.capacity_eq,inP.capacity_eq]

private theorem receive_cached_dry_mass (b inP : Particle) :
    b.dryMass+inP.dryMass = nonWaterCondensedMass (add b.matter inP.matter) := by
  rw [dry_mass_additive,b.dryMass_eq,inP.dryMass_eq]

/-- Fast one-way transfer edit (donor a -> receiver b) avoiding empty-mixture
    addition and zero-offset arithmetic on both cells. -/
def oneWayPortionEditCached (a b qa : Particle) (pa : Portion a.matter)
    (sameA : qa.matter = pa.moved) : PairEdit a b :=
  let outA : Particle := {a with
    matter := pa.remaining
    mass := a.mass-qa.mass
    mass_eq := remaining_cached_mass a qa pa sameA
    chemical := a.chemical-qa.chemical
    chemical_eq := remaining_cached_chemical a qa pa sameA
    capacity := a.capacity-qa.capacity
    capacity_eq := remaining_cached_capacity a qa pa sameA
    dryMass := a.dryMass-qa.dryMass
    dryMass_eq := remaining_cached_dry_mass a qa pa sameA
    energy := a.energy-qa.energy
    px := a.px-qa.px
    py := a.py-qa.py}
  let outB : Particle := {b with
    matter := add b.matter qa.matter
    mass := b.mass+qa.mass
    mass_eq := receive_cached_mass b qa
    chemical := b.chemical+qa.chemical
    chemical_eq := receive_cached_chemical b qa
    capacity := b.capacity+qa.capacity
    capacity_eq := receive_cached_capacity b qa
    dryMass := b.dryMass+qa.dryMass
    dryMass_eq := receive_cached_dry_mass b qa
    energy := b.energy+qa.energy
    px := b.px+qa.px
    py := b.py+qa.py}
  ⟨outA,outB,
   by
     have h := portion_exchange_conserves_every_element a.matter b.matter pa (emptyPortion b.matter)
     simpa only [outA,outB,sameA,exchangePortions,emptyPortion,mixture_add_zero] using h,
   by dsimp [outA,outB]; omega⟩


end Sand2
