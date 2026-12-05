import Sand2.Portions
import Sand2.Mechanics

namespace Sand2
open Chemistry

/-- Both opposing packets use the same face height for gravitational energy.
    Equal counterflows therefore cancel exactly, without inventing heat in a
    uniform gas. Unequal flows retain the gravitational work in total energy. -/
@[inline] def facePotential (height width i j : Nat) (p : Particle) : Int :=
  (potentialEnergy height width i p+potentialEnergy height width j p)/2

private def emptyGasParticle : Particle := makeParticle {} 0

@[noinline] def gasPacketAtTemp (height width i j : Nat) (source : Particle) (matter : Mixture) (t : Int) : Particle :=
  let p := makeParticle matter 0
  let dm := p.mass
  let px := if source.px == 0 then 0 else source.vx*(dm : Int)
  let py := if source.py == 0 then 0 else source.vy*(dm : Int)
  let p := {p with px,py}
  let sensible :=
    if matter.water == 0 then p.capacity*t
    else
      let wm : Int := matter.water*18
      wm*(300900000+2000*(t-10000))-(matter.water : Int)*8314*(t+27315)+p.capacity*t
  let moles := dryGasMoles matter+matter.water
  let flowWork := (moles : Int)*8314*(t+27315)
  let energy := p.chemical+sensible+flowWork+kineticEnergy p+facePotential height width i j p
  {p with energy}

@[inline] def gasPacket (height width i j : Nat) (source : Particle) (matter : Mixture) : Particle :=
  let p := makeParticle matter 0
  let dm := p.mass
  let p := {p with px := source.vx*(dm : Int),py := source.vy*(dm : Int)}
  let t := temperature height width i source
  let sensible := internalEnergyAt matter .steam t
  let moles := dryGasMoles matter+matter.water
  let flowWork := (moles : Int)*8314*(t+27315)
  let energy := p.chemical+sensible+flowWork+kineticEnergy p+facePotential height width i j p
  {p with energy}

def gasFlowEdit (height width i j : Nat) (a b : Particle) (divisor : Nat) : PairEdit a b :=
  let portion := partialGasPortion a.matter divisor (vaporWaterMoles height width i a)
  let q := gasPacket height width i j a portion.moved
  oneWayPortionEditCached a b q portion rfl

/-- Symmetric molecular mixing works at equal pressure, unlike bulk pressure
    relaxation alone. Opposing portions are taken from the same original pair. -/
def gasDiffusionEdit (height width i j : Nat) (a b : Particle) (divisor : Nat) : PairEdit a b :=
  let pa := partialGasPortion a.matter divisor (vaporWaterMoles height width i a)
  let pb := partialGasPortion b.matter divisor (vaporWaterMoles height width j b)
  let qa := gasPacket height width i j a pa.moved
  let qb := gasPacket height width j i b pb.moved
  portionEditCached a b qa qb pa pb rfl rfl

private def makeGasPortion (m : Mixture) (water oxygen nitrogen carbonDioxide hydrogen methane carbonMonoxide : Nat)
    (hw : water <= m.water) (ho : oxygen <= m.oxygen) (hn : nitrogen <= m.nitrogen)
    (hc2 : carbonDioxide <= m.carbonDioxide) (hh : hydrogen <= m.hydrogen)
    (hm4 : methane <= m.methane) (hco : carbonMonoxide <= m.carbonMonoxide) : Portion m :=
  ⟨{water,oxygen,nitrogen,carbonDioxide,hydrogen,methane,carbonMonoxide},
   {m with water := m.water-water,oxygen := m.oxygen-oxygen,nitrogen := m.nitrogen-nitrogen,
           carbonDioxide := m.carbonDioxide-carbonDioxide,hydrogen := m.hydrogen-hydrogen,
           methane := m.methane-methane,carbonMonoxide := m.carbonMonoxide-carbonMonoxide},
   by apply Mixture.ext <;> simp only [add,Nat.add_zero] <;> omega⟩

/-- Fast optional diffusion edit: skips all allocations and safety checks when
    neither side moves gas or opposing equal packets cancel identically. -/
def gasDiffusionEditOpt (height width i j : Nat) (a b : Particle) (divisor : Nat) : Option (PairEdit a b) :=
  let d := max 1 divisor
  let vapA := if a.matter.water == 0 then 0 else vaporWaterMoles height width i a
  let vapB := if b.matter.water == 0 then 0 else vaporWaterMoles height width j b
  let wa := if vapA == 0 then 0 else min a.matter.water (vapA/d)
  let wb := if vapB == 0 then 0 else min b.matter.water (vapB/d)
  let oa := if a.matter.oxygen == 0 then 0 else a.matter.oxygen/d
  let ob := if b.matter.oxygen == 0 then 0 else b.matter.oxygen/d
  let na := if a.matter.nitrogen == 0 then 0 else a.matter.nitrogen/d
  let nb := if b.matter.nitrogen == 0 then 0 else b.matter.nitrogen/d
  let c2a := if a.matter.carbonDioxide == 0 then 0 else a.matter.carbonDioxide/d
  let c2b := if b.matter.carbonDioxide == 0 then 0 else b.matter.carbonDioxide/d
  let ha := if a.matter.hydrogen == 0 then 0 else a.matter.hydrogen/d
  let hb := if b.matter.hydrogen == 0 then 0 else b.matter.hydrogen/d
  let m4a := if a.matter.methane == 0 then 0 else a.matter.methane/d
  let m4b := if b.matter.methane == 0 then 0 else b.matter.methane/d
  let coa := if a.matter.carbonMonoxide == 0 then 0 else a.matter.carbonMonoxide/d
  let cob := if b.matter.carbonMonoxide == 0 then 0 else b.matter.carbonMonoxide/d
  let zeroA := wa == 0 && oa == 0 && na == 0 && c2a == 0 && ha == 0 && m4a == 0 && coa == 0
  let zeroB := wb == 0 && ob == 0 && nb == 0 && c2b == 0 && hb == 0 && m4b == 0 && cob == 0
  if zeroA && zeroB then none
  else if wa == wb && oa == ob && na == nb && c2a == c2b && ha == hb && m4a == m4b && coa == cob then
    let vxa := if a.px == 0 then 0 else a.vx
    let vxb := if b.px == 0 then 0 else b.vx
    let vya := if a.py == 0 then 0 else a.vy
    let vyb := if b.py == 0 then 0 else b.vy
    let ta := temperature height width i a
    let tb := temperature height width j b
    if vxa == vxb && vya == vyb && ta == tb then none
    else
      let moved : Mixture := {water := wa,oxygen := oa,nitrogen := na,carbonDioxide := c2a,hydrogen := ha,methane := m4a,carbonMonoxide := coa}
      let qa := gasPacketAtTemp height width i j a moved ta
      let qb := gasPacketAtTemp height width j i b moved tb
      some ⟨{a with energy := a.energy-qa.energy+qb.energy,px := a.px-qa.px+qb.px,py := a.py-qa.py+qb.py},
            {b with energy := b.energy-qb.energy+qa.energy,px := b.px-qb.px+qa.px,py := b.py-qb.py+qa.py},
            rfl,by dsimp; omega⟩
  else
    have divLe : ∀ x : Nat, (if x == 0 then 0 else x/d) <= x := fun x => by
      split; exact Nat.zero_le _; exact Nat.div_le_self _ _
    have hwa : wa <= a.matter.water := by dsimp only [wa]; split; exact Nat.zero_le _; exact Nat.min_le_left _ _
    have hwb : wb <= b.matter.water := by dsimp only [wb]; split; exact Nat.zero_le _; exact Nat.min_le_left _ _
    if zeroA then
      let pb := makeGasPortion b.matter wb ob nb c2b hb m4b cob hwb (divLe _) (divLe _) (divLe _) (divLe _) (divLe _) (divLe _)
      let qb := gasPacketAtTemp height width j i b pb.moved (temperature height width j b)
      some (portionEditCached a b emptyGasParticle qb (emptyPortion a.matter) pb rfl rfl)
    else if zeroB then
      let pa := makeGasPortion a.matter wa oa na c2a ha m4a coa hwa (divLe _) (divLe _) (divLe _) (divLe _) (divLe _) (divLe _)
      let qa := gasPacketAtTemp height width i j a pa.moved (temperature height width i a)
      some (oneWayPortionEditCached a b qa pa rfl)
    else
      let pa := makeGasPortion a.matter wa oa na c2a ha m4a coa hwa (divLe _) (divLe _) (divLe _) (divLe _) (divLe _) (divLe _)
      let pb := makeGasPortion b.matter wb ob nb c2b hb m4b cob hwb (divLe _) (divLe _) (divLe _) (divLe _) (divLe _) (divLe _)
      let qa := gasPacketAtTemp height width i j a pa.moved (temperature height width i a)
      let qb := gasPacketAtTemp height width j i b pb.moved (temperature height width j b)
      some (portionEditCached a b qa qb pa pb rfl rfl)

theorem gas_diffusion_conserves_every_element (a b : Particle) (d : Nat) :
    atomAdd (atoms (gasDiffusionEdit height width i j a b d).first.matter)
      (atoms (gasDiffusionEdit height width i j a b d).second.matter) =
    atomAdd (atoms a.matter) (atoms b.matter) := (gasDiffusionEdit height width i j a b d).atoms_eq

theorem gas_diffusion_conserves_total_energy (a b : Particle) (d : Nat) :
    (gasDiffusionEdit height width i j a b d).first.energy+
    (gasDiffusionEdit height width i j a b d).second.energy = a.energy+b.energy :=
  (gasDiffusionEdit height width i j a b d).energy_eq

theorem identical_gas_mixtures_are_stationary (m : Mixture) (d : Nat) (v : Bool) :
    exchangePortions m m (gasPortion m d v) (gasPortion m d v) = (m,m) := by
  simp only [exchangePortions,gasPortion,gas_partition_recombines]

/-- 1/3000 exchange per 1/600 s tick at 1 cm spacing corresponds to the rounded
    ordinary-gas diffusivity 0.2 cm²/s. Hydrogen uses a faster 1/1000 exchange. -/
def diffusionDivisor (a b : Mixture) : Nat := if a.hydrogen+b.hydrogen > 0 then ticksPerSecond*5/3 else ticksPerSecond*5

theorem diffusion_divisor_positive (a b : Mixture) : diffusionDivisor a b > 0 := by
  unfold diffusionDivisor; split <;> decide

end Sand2
