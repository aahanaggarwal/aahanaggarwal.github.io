import Std

namespace Sand2.Chemistry

@[inline] def weightedNat (total coefficient quantity : Nat) : Nat :=
  if quantity == 0 then total else total+coefficient*quantity
theorem weightedNat_eq (total coefficient quantity : Nat) :
    weightedNat total coefficient quantity = total+coefficient*quantity := by
  unfold weightedNat
  split
  · rename_i zero
    simp only [beq_iff_eq] at zero
    simp [zero]
  · rfl

@[inline] def weightedInt (total coefficient : Int) (quantity : Nat) : Int :=
  if quantity == 0 then total else total+coefficient*(quantity : Int)
theorem weightedInt_eq (total coefficient : Int) (quantity : Nat) :
    weightedInt total coefficient quantity = total+coefficient*(quantity : Int) := by
  unfold weightedInt
  split
  · rename_i zero
    simp only [beq_iff_eq] at zero
    simp [zero]
  · rfl

/-- Molecule counts are nonnegative integer quanta. Mixtures can hold products
    and reactants simultaneously; a visible material label is not the matter. -/
structure Mixture where
  water : Nat := 0
  oxygen : Nat := 0
  nitrogen : Nat := 0
  carbonDioxide : Nat := 0
  biomass : Nat := 0
  oil : Nat := 0
  carbon : Nat := 0
  silica : Nat := 0
  salt : Nat := 0
  acid : Nat := 0
  carbonate : Nat := 0
  calciumChloride : Nat := 0
  iron : Nat := 0
  rust : Nat := 0
  ironChloride : Nat := 0
  hydrogen : Nat := 0
  nitrate : Nat := 0
  sulfur : Nat := 0
  sulfide : Nat := 0
  methane : Nat := 0
  carbonMonoxide : Nat := 0
  deriving Repr, BEq, Inhabited

structure Atoms where
  h : Nat := 0
  o : Nat := 0
  c : Nat := 0
  si : Nat := 0
  na : Nat := 0
  cl : Nat := 0
  ca : Nat := 0
  fe : Nat := 0
  k : Nat := 0
  n : Nat := 0
  s : Nat := 0
  deriving Repr, BEq

theorem Atoms.ext {a b : Atoms}
    (h_h : a.h = b.h)
    (h_o : a.o = b.o)
    (h_c : a.c = b.c)
    (h_si : a.si = b.si)
    (h_na : a.na = b.na)
    (h_cl : a.cl = b.cl)
    (h_ca : a.ca = b.ca)
    (h_fe : a.fe = b.fe)
    (h_k : a.k = b.k)
    (h_n : a.n = b.n)
    (h_s : a.s = b.s)
    : a = b := by cases a; cases b; simp_all

def atoms (m : Mixture) : Atoms := {
  h := 2*m.water + 2*m.biomass + 2*m.oil + m.acid + 2*m.hydrogen + 4*m.methane
  o := m.water + 2*m.oxygen + 2*m.carbonDioxide + m.biomass + 2*m.silica + 3*m.carbonate + 3*m.rust + 3*m.nitrate + m.carbonMonoxide
  c := m.carbonDioxide + m.biomass + m.oil + m.carbon + m.carbonate + m.methane + m.carbonMonoxide
  si := m.silica
  na := m.salt
  cl := m.salt + m.acid + 2*m.calciumChloride + 2*m.ironChloride
  ca := m.carbonate + m.calciumChloride
  fe := m.iron + 2*m.rust + m.ironChloride
  k := m.nitrate + 2*m.sulfide
  n := 2*m.nitrogen + m.nitrate
  s := m.sulfur + m.sulfide
}

def mass (m : Mixture) : Nat :=
  let a := atoms m
  a.h+16*a.o+12*a.c+28*a.si+23*a.na+35*a.cl+40*a.ca+56*a.fe+39*a.k+14*a.n+32*a.s

@[inline] def sparseMass (m : Mixture) : Nat :=
  let total := weightedNat 0 18 m.water
  let total := weightedNat total 32 m.oxygen
  let total := weightedNat total 28 m.nitrogen
  let total := weightedNat total 44 m.carbonDioxide
  let total := weightedNat total 30 m.biomass
  let total := weightedNat total 14 m.oil
  let total := weightedNat total 12 m.carbon
  let total := weightedNat total 60 m.silica
  let total := weightedNat total 58 m.salt
  let total := weightedNat total 36 m.acid
  let total := weightedNat total 100 m.carbonate
  let total := weightedNat total 110 m.calciumChloride
  let total := weightedNat total 56 m.iron
  let total := weightedNat total 160 m.rust
  let total := weightedNat total 126 m.ironChloride
  let total := weightedNat total 2 m.hydrogen
  let total := weightedNat total 101 m.nitrate
  let total := weightedNat total 32 m.sulfur
  let total := weightedNat total 110 m.sulfide
  let total := weightedNat total 16 m.methane
  weightedNat total 28 m.carbonMonoxide

@[csimp] theorem mass_sparse_compilation : mass = sparseMass := by
  funext m
  simp only [sparseMass,weightedNat_eq,mass,atoms]
  omega

inductive Reaction where
  | burnBiomass | burnOil | burnCarbon | burnHydrogen | rustIron | dissolveCarbonate | dissolveIron | gunpowder | burnMethane | burnCarbonMonoxide | partialMethane
  deriving DecidableEq, BEq, Repr

def permitted (r : Reaction) (m : Mixture) (q : Nat) : Prop := match r with
  | .burnBiomass => 1*q ≤ m.biomass ∧ 1*q ≤ m.oxygen
  | .burnOil => 2*q ≤ m.oil ∧ 3*q ≤ m.oxygen
  | .burnCarbon => 1*q ≤ m.carbon ∧ 1*q ≤ m.oxygen
  | .burnHydrogen => 2*q ≤ m.hydrogen ∧ 1*q ≤ m.oxygen
  | .rustIron => 4*q ≤ m.iron ∧ 3*q ≤ m.oxygen
  | .dissolveCarbonate => 1*q ≤ m.carbonate ∧ 2*q ≤ m.acid
  | .dissolveIron => 1*q ≤ m.iron ∧ 2*q ≤ m.acid
  | .gunpowder => 2*q ≤ m.nitrate ∧ 1*q ≤ m.sulfur ∧ 3*q ≤ m.carbon

  | .burnMethane => q ≤ m.methane ∧ 2*q ≤ m.oxygen
  | .burnCarbonMonoxide => 2*q ≤ m.carbonMonoxide ∧ q ≤ m.oxygen
  | .partialMethane => 2*q ≤ m.methane ∧ 3*q ≤ m.oxygen

instance (r : Reaction) (m : Mixture) (q : Nat) : Decidable (permitted r m q) := by cases r <;> unfold permitted <;> infer_instance

def capacity (r : Reaction) (m : Mixture) : Nat := match r with
  | .burnBiomass => min (m.biomass/1) ((m.oxygen/1))
  | .burnOil => min (m.oil/2) ((m.oxygen/3))
  | .burnCarbon => min (m.carbon/1) ((m.oxygen/1))
  | .burnHydrogen => min (m.hydrogen/2) ((m.oxygen/1))
  | .rustIron => min (m.iron/4) ((m.oxygen/3))
  | .dissolveCarbonate => min (m.carbonate/1) ((m.acid/2))
  | .dissolveIron => min (m.iron/1) ((m.acid/2))
  | .gunpowder => min (m.nitrate/2) (min (m.sulfur/1) ((m.carbon/3)))

  | .burnMethane => min m.methane (m.oxygen/2)
  | .burnCarbonMonoxide => min (m.carbonMonoxide/2) m.oxygen
  | .partialMethane => min (m.methane/2) (m.oxygen/3)

/-- Stoichiometric products; evaluated only when reactants are available. -/
def products (r : Reaction) (m : Mixture) (q : Nat) : Mixture := match r with
  | .burnBiomass => {m with biomass := m.biomass-1*q, oxygen := m.oxygen-1*q, carbonDioxide := m.carbonDioxide+1*q, water := m.water+1*q}
  | .burnOil => {m with oil := m.oil-2*q, oxygen := m.oxygen-3*q, carbonDioxide := m.carbonDioxide+2*q, water := m.water+2*q}
  | .burnCarbon => {m with carbon := m.carbon-1*q, oxygen := m.oxygen-1*q, carbonDioxide := m.carbonDioxide+1*q}
  | .burnHydrogen => {m with hydrogen := m.hydrogen-2*q, oxygen := m.oxygen-1*q, water := m.water+2*q}
  | .rustIron => {m with iron := m.iron-4*q, oxygen := m.oxygen-3*q, rust := m.rust+2*q}
  | .dissolveCarbonate => {m with carbonate := m.carbonate-1*q, acid := m.acid-2*q, calciumChloride := m.calciumChloride+1*q, water := m.water+1*q, carbonDioxide := m.carbonDioxide+1*q}
  | .dissolveIron => {m with iron := m.iron-1*q, acid := m.acid-2*q, ironChloride := m.ironChloride+1*q, hydrogen := m.hydrogen+1*q}
  | .gunpowder => {m with nitrate := m.nitrate-2*q, sulfur := m.sulfur-1*q, carbon := m.carbon-3*q, sulfide := m.sulfide+1*q, nitrogen := m.nitrogen+1*q, carbonDioxide := m.carbonDioxide+3*q}

  | .burnMethane => {m with methane := m.methane-q,oxygen := m.oxygen-2*q,carbonDioxide := m.carbonDioxide+q,water := m.water+2*q}
  | .burnCarbonMonoxide => {m with carbonMonoxide := m.carbonMonoxide-2*q,oxygen := m.oxygen-q,carbonDioxide := m.carbonDioxide+2*q}
  | .partialMethane => {m with methane := m.methane-2*q,oxygen := m.oxygen-3*q,carbonMonoxide := m.carbonMonoxide+2*q,water := m.water+4*q}

def react (r : Reaction) (m : Mixture) (q : Nat) : Mixture :=
  if permitted r m q then products r m q else m

/-- This theorem checks every declared reaction for arbitrary inventories and
    arbitrary reaction extent, not just a finite collection of examples. -/
theorem reactions_conserve_every_element (r : Reaction) (m : Mixture) (q : Nat) :
    atoms (react r m q) = atoms m := by
  unfold react
  split
  · rename_i available
    cases r <;> apply Atoms.ext <;> simp_all [permitted,products,atoms] <;> omega
  · rfl

theorem reactions_conserve_mass (r : Reaction) (m : Mixture) (q : Nat) :
    mass (react r m q) = mass m := by
  unfold mass
  rw [reactions_conserve_every_element]

theorem extent_iff_available (r : Reaction) (m : Mixture) (q : Nat) :
    permitted r m q ↔ q ≤ capacity r m := by
  cases r <;> simp [permitted,capacity] <;> omega

theorem maximum_extent_valid (r : Reaction) (m : Mixture) : permitted r m (capacity r m) :=
  (extent_iff_available r m _).mpr (by omega)

theorem impossible_reaction_unchanged (r : Reaction) (m : Mixture) (q : Nat)
    (unavailable : ¬permitted r m q) : react r m q = m := by simp [react,unavailable]

theorem excess_extent_rejected (r : Reaction) (m : Mixture) (q : Nat)
    (tooMuch : capacity r m < q) : react r m q = m := by
  apply impossible_reaction_unchanged
  rw [extent_iff_available]
  omega

theorem zero_extent_unchanged (r : Reaction) (m : Mixture) : react r m 0 = m := by
  cases r <;> simp [react,permitted,products]

end Sand2.Chemistry
