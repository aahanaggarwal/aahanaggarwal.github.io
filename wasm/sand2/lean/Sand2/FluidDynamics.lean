import Sand2.PhasePressure
import Sand2.Transport
import Sand2.EditSafety
import Sand2.Mechanics

namespace Sand2
open Chemistry

/-- Upwind volume advection of the complete local phase mixture. All molecular
    species use the same fraction; gases are never fabricated as displaced-cell
    placeholders. A pure-water donor cannot transport another chamber's air. -/
def mixtureRequest (m : Mixture) (fraction : Nat) : Mixture :=
  let q := min cellVolume fraction
  {water := m.water*q/cellVolume,oxygen := m.oxygen*q/cellVolume,
   nitrogen := m.nitrogen*q/cellVolume,carbonDioxide := m.carbonDioxide*q/cellVolume,
   biomass := m.biomass*q/cellVolume,oil := m.oil*q/cellVolume,carbon := m.carbon*q/cellVolume,
   silica := m.silica*q/cellVolume,salt := m.salt*q/cellVolume,acid := m.acid*q/cellVolume,
   carbonate := m.carbonate*q/cellVolume,calciumChloride := m.calciumChloride*q/cellVolume,
   iron := m.iron*q/cellVolume,rust := m.rust*q/cellVolume,ironChloride := m.ironChloride*q/cellVolume,
   hydrogen := m.hydrogen*q/cellVolume,nitrate := m.nitrate*q/cellVolume,
   sulfur := m.sulfur*q/cellVolume,sulfide := m.sulfide*q/cellVolume,
   methane := m.methane*q/cellVolume,carbonMonoxide := m.carbonMonoxide*q/cellVolume}

theorem fluid_transport_does_not_invent_absent_gases (m : Mixture) (fraction : Nat)
    (oxygen : m.oxygen = 0) (nitrogen : m.nitrogen = 0)
    (co2 : m.carbonDioxide = 0) (hydrogen : m.hydrogen = 0)
    (methane : m.methane = 0) (carbonMonoxide : m.carbonMonoxide = 0) :
    (mixtureRequest m fraction).oxygen = 0 ∧ (mixtureRequest m fraction).nitrogen = 0 ∧
    (mixtureRequest m fraction).carbonDioxide = 0 ∧ (mixtureRequest m fraction).hydrogen = 0 ∧
    (mixtureRequest m fraction).methane = 0 ∧ (mixtureRequest m fraction).carbonMonoxide = 0 := by
  simp [mixtureRequest,oxygen,nitrogen,co2,hydrogen,methane,carbonMonoxide]

@[inline] def scaleAmount (amount q : Nat) : Nat :=
  if amount == 0 then 0 else amount*q/cellVolume

theorem scale_amount_eq (amount q : Nat) : scaleAmount amount q = amount*q/cellVolume := by
  unfold scaleAmount
  split
  · rename_i zero
    simp only [beq_iff_eq] at zero
    simp [zero]
  · rfl

def mixtureRequestFast (m : Mixture) (fraction : Nat) : Mixture :=
  let q := min cellVolume fraction
  {water := scaleAmount m.water q,oxygen := scaleAmount m.oxygen q,
   nitrogen := scaleAmount m.nitrogen q,carbonDioxide := scaleAmount m.carbonDioxide q,
   biomass := scaleAmount m.biomass q,oil := scaleAmount m.oil q,carbon := scaleAmount m.carbon q,
   silica := scaleAmount m.silica q,salt := scaleAmount m.salt q,acid := scaleAmount m.acid q,
   carbonate := scaleAmount m.carbonate q,calciumChloride := scaleAmount m.calciumChloride q,
   iron := scaleAmount m.iron q,rust := scaleAmount m.rust q,ironChloride := scaleAmount m.ironChloride q,
   hydrogen := scaleAmount m.hydrogen q,nitrate := scaleAmount m.nitrate q,
   sulfur := scaleAmount m.sulfur q,sulfide := scaleAmount m.sulfide q,
   methane := scaleAmount m.methane q,carbonMonoxide := scaleAmount m.carbonMonoxide q}

@[csimp] theorem mixture_request_sparse_compilation : mixtureRequest = mixtureRequestFast := by
  funext m fraction
  simp only [mixtureRequest,mixtureRequestFast,scale_amount_eq]

/-- Internal energy is advected with the local mixture. Pressure work crosses
    the same physical face for both gas and liquid, including air displaced by
    a moving surface. The global total remains an exact integer inventory. -/
@[inline] def fluidPacketFrom (height width i j : Nat) (source q : Particle)
    (volume facePressure : Nat) : Particle :=
  let dm := q.mass
  let px := if source.px == 0 then 0 else source.vx*(dm : Int)
  let py := if source.py == 0 then 0 else source.vy*(dm : Int)
  let q := {q with px,py}
  let internal := thermalEnergy height width i source*(dm : Int)/max 1 source.mass
  let work : Int := if volume == 0 || facePressure == 0 then 0 else facePressure*volume/100000
  {q with energy := q.chemical+internal+kineticEnergy q+facePotential height width i j q+work}

@[inline] def fluidPacket (height width i j : Nat) (source : Particle) (matter : Mixture)
    (volume facePressure : Nat) : Particle :=
  fluidPacketFrom height width i j source (makeParticle matter 0) volume facePressure

/-- Exact phase-separated internal energy for a transferred packet at temperature t.
    Keeps vapor latent heat with vapor molecules, liquid fusion energy with liquid
    water, and mineral fusion energy with the actual molten iron/silica counts so
    phase-preferential transport never over-subtracts latent heat on a plateau. -/
@[inline] def packetInternalEnergy (q : Particle) (vapWater liqWater moltenFe moltenSi : Nat) (t : Int) : Int :=
  let mFe := min q.matter.iron moltenFe
  let mSi := min q.matter.silica moltenSi
  let dry := q.capacity*t +
    (if mFe == 0 then 0 else ((mFe*56*24700000 : Nat) : Int)) +
    (if mSi == 0 then 0 else ((mSi*60*15000000 : Nat) : Int))
  if q.matter.water == 0 then dry
  else
    let lw := min q.matter.water liqWater
    let vw := min (q.matter.water-lw) vapWater
    let iw := q.matter.water-lw-vw
    let waterE :=
      (if lw == 0 then 0 else ((lw*18*33400000 : Nat) : Int) + (lw : Int)*75240*t) +
      (if vw == 0 then 0 else ((vw*4829103090 : Nat) : Int) + (vw : Int)*27686*t) +
      (if iw == 0 then 0 else (iw : Int)*37800*t)
    dry+waterE

@[inline] def phasePacketFrom (height width i j : Nat) (source q : Particle)
    (vapWater liqWater moltenFe moltenSi : Nat) (t : Int) (volume facePressure : Nat) : Particle :=
  let dm := q.mass
  let px := if source.px == 0 then 0 else source.vx*(dm : Int)
  let py := if source.py == 0 then 0 else source.vy*(dm : Int)
  let q := {q with px,py}
  let internal := packetInternalEnergy q vapWater liqWater moltenFe moltenSi t
  let work : Int := if volume == 0 || facePressure == 0 then 0 else facePressure*volume/100000
  {q with energy := q.chemical+internal+kineticEnergy q+facePotential height width i j q+work}

/-- Scale pressure-volume work to the actually transferred mass when donor
    clamping reduces the packet below the requested mixture. An empty packet
    cannot transfer phantom P*dV energy out of a depleted cell. -/
def actualAdvectedVolumeMass (movedMass reqMass requestedVolume : Nat) : Nat :=
  if movedMass == reqMass then (if movedMass == 0 then 0 else requestedVolume)
  else requestedVolume*movedMass/max 1 reqMass

def actualAdvectedVolume (moved request : Mixture) (requestedVolume : Nat) : Nat :=
  actualAdvectedVolumeMass (Chemistry.mass moved) (Chemistry.mass request) requestedVolume

theorem empty_fluid_transfer_does_no_pressure_work (request : Mixture) (requestedVolume : Nat) :
    actualAdvectedVolume {} request requestedVolume = 0 := by
  unfold actualAdvectedVolume actualAdvectedVolumeMass
  have zeroMass : Chemistry.mass {} = 0 := rfl
  simp [zeroMass]

def requestedFluidFlowEditMass (height width i j : Nat) (a b source : Particle)
    (request : Mixture) (reqMass fraction facePressure : Nat) : PairEdit a b :=
  let portion := requestedPortion a.matter request
  let base := makeParticle portion.moved 0
  let volume := actualAdvectedVolumeMass base.mass reqMass (min cellVolume fraction)
  let packet := fluidPacketFrom height width i j source base volume facePressure
  oneWayPortionEditCached a b packet portion rfl

def phaseFluidFlowEditMass (height width i j : Nat) (a b source : Particle)
    (request : Mixture) (reqMass reqVapWater reqLiqWater reqMoltenFe reqMoltenSi : Nat) (t : Int)
    (fraction facePressure : Nat) : PairEdit a b :=
  let portion := requestedPortion a.matter request
  let base := makeParticle portion.moved 0
  let volume := actualAdvectedVolumeMass base.mass reqMass (min cellVolume fraction)
  let (vw, lw) :=
    if base.matter.water == request.water then (reqVapWater, reqLiqWater)
    else if request.water == 0 then (0, 0)
    else
      let v := min base.matter.water (reqVapWater*base.matter.water/request.water)
      (v, min (base.matter.water-v) (reqLiqWater*base.matter.water/request.water))
  let mFe :=
    if base.matter.iron == request.iron then reqMoltenFe
    else if request.iron == 0 then 0
    else min base.matter.iron (reqMoltenFe*base.matter.iron/request.iron)
  let mSi :=
    if base.matter.silica == request.silica then reqMoltenSi
    else if request.silica == 0 then 0
    else min base.matter.silica (reqMoltenSi*base.matter.silica/request.silica)
  let packet := phasePacketFrom height width i j source base vw lw mFe mSi t volume facePressure
  oneWayPortionEditCached a b packet portion rfl

def requestedFluidFlowEdit (height width i j : Nat) (a b source : Particle)
    (request : Mixture) (fraction facePressure : Nat) : PairEdit a b :=
  requestedFluidFlowEditMass height width i j a b source request (Chemistry.mass request) fraction facePressure

def fluidFlowEdit (height width i j : Nat) (a b source : Particle)
    (fraction facePressure : Nat) : PairEdit a b :=
  requestedFluidFlowEdit height width i j a b source (mixtureRequest source.matter fraction) fraction facePressure

theorem cached_advection_request_matches_original (a b source : Particle) (fraction pressure : Nat) :
    requestedFluidFlowEdit height width i j a b source (mixtureRequest source.matter fraction) fraction pressure =
      fluidFlowEdit height width i j a b source fraction pressure := rfl

theorem fluid_flow_conserves_every_molecule (a b source : Particle) (fraction pressure : Nat) :
    add (fluidFlowEdit height width i j a b source fraction pressure).first.matter
      (fluidFlowEdit height width i j a b source fraction pressure).second.matter = add a.matter b.matter :=
  by
    have h := portion_exchange_conserves_every_molecule a.matter b.matter
      (requestedPortion a.matter (mixtureRequest source.matter fraction)) (emptyPortion b.matter)
    simpa only [fluidFlowEdit,requestedFluidFlowEdit,requestedFluidFlowEditMass,oneWayPortionEditCached,
      fluidPacketFrom,makeParticle,exchangePortions,emptyPortion,mixture_add_zero] using h

theorem fluid_flow_conserves_total_energy (a b source : Particle) (fraction pressure : Nat) :
    (fluidFlowEdit height width i j a b source fraction pressure).first.energy+
      (fluidFlowEdit height width i j a b source fraction pressure).second.energy = a.energy+b.energy :=
  (fluidFlowEdit height width i j a b source fraction pressure).energy_eq

def velocityMicrometres (speed : Float) : Int :=
  let speed := finiteClamp (-3) 3 speed
  let amount : Int := min 3000000 (floatAbs speed*1000000).toUInt64.toNat
  if speed < 0 then -amount else amount

theorem fluid_velocity_bound (speed : Float) :
    -3000000 <= velocityMicrometres speed ∧ velocityMicrometres speed <= 3000000 := by
  dsimp only [velocityMicrometres]
  split <;> omega

/-- Incremental pressure/wall impulses avoid timestep-independent kinetic-energy
    changes from repeatedly averaging the absolute neighbouring velocities. -/
def fluidCellVelocity (g : FluidGeometry) (velocity : FluidVelocity) (i : Nat) : Float × Float :=
  let dul := if i%g.width > 0 then floatAt velocity.u (i-1)-floatAt velocity.rawU (i-1) else 0
  let dur := floatAt velocity.u i-floatAt velocity.rawU i
  let dvu := if i/g.width > 0 then floatAt velocity.v (i-g.width)-floatAt velocity.rawV (i-g.width) else 0
  let dvd := floatAt velocity.v i-floatAt velocity.rawV i
  (floatAt velocity.cellU i+(dul+dur)/2,floatAt velocity.cellV i+(dvu+dvd)/2)

@[noinline] def advectFluidFace (snapshot : World width height) (velocity : FluidVelocity)
    (i j : Nat) (amount : Float) (vertical : Bool := false) : Physics width height Unit := do
  if floatAbs amount < 0.0000000001 then return
  let source := if amount >= 0 then i else j
  let target := if amount >= 0 then j else i
  let original := read snapshot source
  if original.mass == 0 then return
  let fraction := (floatAbs amount*floatNat cellVolume).toUInt64.toNat
  let facePressure := (floatMax 0 ((floatAt velocity.pressure i+floatAt velocity.pressure j)/2)*1000).toUInt64.toNat
  -- Phase-preferential vertical VOF advection: in a stratified mixed cell,
  -- gas/steam exits the top face first and liquid exits the bottom face first.
  if vertical && (original.matter.water > 0 || original.dryMass > 0) then
    let h := thermalEnergy height width source original
    let liq := liquidMatterFromInternalEnergy original h
    let lv := referenceLiquidVolume liq
    if lv > 0 && lv < cellVolume then
      let gv := cellVolume-lv
      let f := min cellVolume fraction
      let upward := target < source
      let (gasVol, liqVol) := if upward then (min f gv, f-min f gv) else (f-min f lv, min f lv)
      let gasScale := if gasVol == 0 then 0 else min cellVolume (gasVol*cellVolume/gv)
      let liqScale := if liqVol == 0 then 0 else min cellVolume (liqVol*cellVolume/lv)
      let vap := if original.matter.water == 0 then 0 else vaporWaterFromEnthalpy original h
      let condW := original.matter.water-vap
      let reqVapW := scaleAmount vap gasScale
      let reqCondW := scaleAmount condW liqScale
      let m := original.matter
      let request : Mixture := {
        water := reqVapW+reqCondW,
        oxygen := scaleAmount m.oxygen gasScale,
        nitrogen := scaleAmount m.nitrogen gasScale,
        carbonDioxide := scaleAmount m.carbonDioxide gasScale,
        hydrogen := scaleAmount m.hydrogen gasScale,
        methane := scaleAmount m.methane gasScale,
        carbonMonoxide := scaleAmount m.carbonMonoxide gasScale,
        biomass := scaleAmount m.biomass liqScale,
        oil := scaleAmount m.oil liqScale,
        carbon := scaleAmount m.carbon liqScale,
        silica := scaleAmount m.silica liqScale,
        salt := scaleAmount m.salt liqScale,
        acid := scaleAmount m.acid liqScale,
        carbonate := scaleAmount m.carbonate liqScale,
        calciumChloride := scaleAmount m.calciumChloride liqScale,
        iron := scaleAmount m.iron liqScale,
        rust := scaleAmount m.rust liqScale,
        ironChloride := scaleAmount m.ironChloride liqScale,
        nitrate := scaleAmount m.nitrate liqScale,
        sulfur := scaleAmount m.sulfur liqScale,
        sulfide := scaleAmount m.sulfide liqScale }
      let reqMass := Chemistry.mass request
      if reqMass == 0 then return
      let t := temperatureFromEnthalpy original h
      let liqW := if condW == 0 then 0 else
        let totalLiqW := liquidWaterFromInternalEnergy original h
        min reqCondW (reqCondW*totalLiqW/condW)
      let reqMoltenFe := if m.iron == 0 then 0 else min request.iron (request.iron*liq.iron/m.iron)
      let reqMoltenSi := if m.silica == 0 then 0 else min request.silica (request.silica*liq.silica/m.silica)
      Physics.pair source target fun a b =>
        phaseFluidFlowEditMass height width source target a b original request reqMass reqVapW liqW reqMoltenFe reqMoltenSi t fraction facePressure
      return
  let request := mixtureRequest original.matter fraction
  let reqMass := Chemistry.mass request
  if reqMass == 0 then return
  Physics.pair source target fun a b => requestedFluidFlowEditMass height width source target a b original request reqMass fraction facePressure

@[noinline] def fluidCandidate (dt : Float) : Physics width height Unit := do
  let geometry := fluidGeometry (← Physics.getWorld)
  let velocity := projectFluid geometry dt
  let mut valid := !velocity.residual.isNaN && !velocity.residual.isInf && velocity.residual <= 0.00000001
  for i in [:width*height] do
    if !fieldBool geometry.active i then continue
    let outgoing := floatMax 0 (floatAt velocity.u i)+
      (if i%width > 0 then floatMax 0 (-floatAt velocity.u (i-1)) else 0)+
      floatMax 0 (floatAt velocity.v i)+
      (if i/width > 0 then floatMax 0 (-floatAt velocity.v (i-width)) else 0)
    let p := floatAt velocity.pressure i
    if outgoing*dt/0.01 > 0.45 || p.isNaN || p.isInf || p < 0 then valid := false
  let residual := if valid then (velocity.residual*1000000000000).toUInt64.toNat else 1000000000000
  Physics.metadata (fun w => {w with fluidResidual := residual}) (by intro w; rfl)
  if !valid then return
  for i in [:width*height] do
    if fieldBool geometry.active i then
      let cellVelocity := fluidCellVelocity geometry velocity i
      let vx := velocityMicrometres cellVelocity.1
      let vy := velocityMicrometres cellVelocity.2
      let pressure := (floatMax 0 (floatAt velocity.pressure i)*1000).toUInt64.toNat
      Physics.singleOpt i fun p =>
        let px := if vx == 0 then 0 else (p.mass : Int)*vx
        let py := if vy == 0 then 0 else (p.mass : Int)*vy
        if px == p.px && py == p.py && p.rx == 0 && p.ry == 0 && pressure == p.mechanicalPressure then none
        else some ⟨{p with px,py,rx := 0,ry := 0,mechanicalPressure := pressure},rfl,rfl⟩
  let snapshot ← Physics.getWorld
  let reverse := snapshot.generation%2 == 1
  for k in [:width*height] do
    let i := if reverse then width*height-1-k else k
    if i%width+1 < width then advectFluidFace snapshot velocity i (i+1) (floatAt velocity.u i*dt/0.01) false
    if i/width+1 < height then advectFluidFace snapshot velocity i (i+width) (floatAt velocity.v i*dt/0.01) true
  for i in [:width*height] do
    Physics.singleOpt i fun p =>
      if p.anchored then none
      else
        let h := thermalEnergy height width i p
        let eq := equilibriumParticleFromInternalEnergy p h
        if eq.mechanicalPressure == p.mechanicalPressure && eq.phasePressure == p.phasePressure then none
        else some ⟨eq,congrArg atoms (flash_equilibrium_preserves_every_molecule p h),flash_equilibrium_preserves_total_energy p h⟩

def cellLiquidOverflow (height width i : Nat) (p : Particle) : Nat :=
  occupiedLiquidVolume height width i p-(cellVolume+10000)

def cellLiquidOverflowFast (height width i : Nat) (p : Particle) : Nat :=
  if p.matter.water == 0 && p.matter.oil == 0 && p.matter.silica == 0 && p.matter.iron == 0 then 0
  else if p.dryMass == 0 && (p.matter.water <= 55550000 || (p.matter.water <= 55555611 && p.mechanicalPressure >= 101325000)) then 0
  else occupiedLiquidVolume height width i p-(cellVolume+10000)

theorem cell_liquid_overflow_fast_matches (height width i : Nat) (p : Particle) :
    cellLiquidOverflowFast height width i p = cellLiquidOverflow height width i p := by
  unfold cellLiquidOverflowFast cellLiquidOverflow
  split
  · rename_i noneLiq
    have lv0 : liquidVolume height width i p = 0 := by
      rw [← liquid_volume_fast_matches_reference]
      unfold liquidVolumeFast
      simp [noneLiq]
    simp [occupiedLiquidVolume,lv0]
  · split
    · rename_i safeW
      simp only [Bool.and_eq_true,Bool.or_eq_true,beq_iff_eq,decide_eq_true_eq] at safeW
      have lvBound : liquidVolume height width i p <= 180*p.matter.water := by
        rw [← liquid_volume_fast_matches_reference]
        unfold liquidVolumeFast
        have wBound := liquid_water_cannot_exceed_inventory (height := height) (width := width) (i := i) p
        split
        · omega
        · simp [safeW.1]; omega
      unfold occupiedLiquidVolume
      dsimp only
      split
      · omega
      · have denomPos : 0 < liquidBulkModulus+p.mechanicalPressure-101325000 := by
          dsimp [liquidBulkModulus]; omega
        have occBound : liquidVolume height width i p*liquidBulkModulus/
            (liquidBulkModulus+p.mechanicalPressure-101325000) <= cellVolume+10000 := by
          apply Nat.le_of_lt_succ
          apply (Nat.div_lt_iff_lt_mul denomPos).2
          rcases safeW.2 with hlo | ⟨hhi,hp⟩
          · dsimp [liquidBulkModulus,cellVolume] at *
            have h1 : liquidVolume height width i p <= 180*55550000 := by omega
            have h2 := Nat.mul_le_mul_right 2200000000000 h1
            omega
          · dsimp [liquidBulkModulus,cellVolume] at *
            have h1 : liquidVolume height width i p <= 180*55555611 := by omega
            have h2 := Nat.mul_le_mul_right 2200000000000 h1
            omega
        omega
    · rfl

@[csimp] theorem compile_cell_liquid_overflow_fast : cellLiquidOverflow = cellLiquidOverflowFast := by
  funext height width i p
  exact (cell_liquid_overflow_fast_matches height width i p).symm

def fluidOverflow (w : World width height) : Nat := Id.run do
  let mut excess := 0
  for i in [:width*height] do
    excess := excess+cellLiquidOverflow height width i (read w i)
  return excess
/-- A total tail-recursive Kelvin-admissibility checker. -/
def kelvinScan (w : World width height) : Nat → Nat → Bool
  | 0,_ => true
  | remaining+1,start =>
    decide (cellTemperature w start >= -27315) && kelvinScan w remaining (start+1)

theorem kelvin_scan_sound_and_complete (w : World width height) (remaining start : Nat) :
    kelvinScan w remaining start = true ↔
    ∀ offset, offset < remaining → cellTemperature w (start+offset) >= -27315 := by
  induction remaining generalizing start with
  | zero => simp [kelvinScan]
  | succ remaining ih =>
    rw [kelvinScan,Bool.and_eq_true,decide_eq_true_eq,ih]
    constructor
    · rintro ⟨first,rest⟩ offset inside
      cases offset with
      | zero => simpa only [Nat.add_zero] using first
      | succ offset =>
        have value := rest offset (by omega)
        have same : (start+1)+offset = start+(offset+1) := by omega
        rw [same] at value
        exact value
    · intro valid
      constructor
      · simpa only [Nat.add_zero] using valid 0 (by omega)
      · intro offset inside
        have value := valid (offset+1) (by omega)
        have same : (start+1)+offset = start+(offset+1) := by omega
        rw [same]
        exact value

def kelvinScanFast (w : World width height) : Nat → Nat → Bool
  | 0,_ => true
  | remaining+1,start =>
    kelvinAdmissible height width start (read w start) && kelvinScanFast w remaining (start+1)

@[csimp] theorem compile_kelvin_scan_energy_guard : @kelvinScan = @kelvinScanFast := by
  funext width height w remaining
  induction remaining with
  | zero => rfl
  | succ remaining ih =>
    funext start
    simp only [kelvinScan,kelvinScanFast,kelvinAdmissible,cellTemperature,congrFun ih (start+1)] <;> rfl

def fluidCandidateAccept (before after : World width height) : Bool :=
  kelvinScan after (width*height) 0 && decide (fluidOverflow after <= fluidOverflow before) && decide (after.fluidResidual <= 10000)

theorem fluid_acceptance_sound_and_complete (before after : World width height) :
    fluidCandidateAccept before after = true ↔
    (∀ i, i < width*height → cellTemperature after i >= -27315) ∧
      fluidOverflow after <= fluidOverflow before ∧ after.fluidResidual <= 10000 := by
  simp only [fluidCandidateAccept,Bool.and_eq_true,decide_eq_true_eq,kelvin_scan_sound_and_complete,Nat.zero_add,and_assoc]

/-- Atomic candidates are retried with half timesteps, preserving the complete
    original state on rejection. Failed minimum steps are explicitly counted. -/
def adaptiveFluid : Nat → Float → Physics width height Unit
  | 0,dt => do
    let accepted ← Physics.transaction (fluidCandidate dt) fluidCandidateAccept
    if !accepted then
      Physics.metadata (fun w => {w with rejectedFluidSubsteps := w.rejectedFluidSubsteps+1}) (by intro w; rfl)
  | depth+1,dt => do
    let accepted ← Physics.transaction (fluidCandidate dt) fluidCandidateAccept
    if !accepted then
      adaptiveFluid depth (dt/2)
      adaptiveFluid depth (dt/2)

@[noinline] def fluidStep : Physics width height Unit := do
  let w ← Physics.getWorld
  let mut speed := (0 : Float)
  for i in [:width*height] do
    let p := read w i
    if (p.px != 0 || p.py != 0) && !fluidObstacle height width i p then
      speed := floatMax speed (floatAbs (floatInt p.vx/1000000)+floatAbs (floatInt p.vy/1000000))
  let rate := floatNat ticksPerSecond
  let substeps := min 32 (max 1 (((speed+9.81/rate)/(rate*0.004)).toUInt64.toNat+1))
  let dt := 1/(rate*floatNat substeps)
  for _ in [:substeps] do adaptiveFluid 6 dt

theorem fluid_solver_preserves_every_element_and_energy (w : World width height) :
    Conserves w (fluidStep.run w).2 := fluidStep.preserves w

/-- Conservative vertical phase-slip (drift-flux): liquid droplets settle cleanly
    into gas space below, boiling steam bubbles rise out of liquid, and immiscible
    liquids separate by density. Uses proved Portion edits so every element and
    total energy remain exactly conserved. -/
private def equilibriumUpdate (height width i : Nat) (p : Particle) : Particle :=
  if p.anchored then p else equilibriumParticleFromInternalEnergy p (thermalEnergy height width i p)

private def phaseSlipEdit (height width upper lower : Nat) (a b : Particle) : Option (PairEdit a b) :=
  if a.anchored || b.anchored then none
  else if a.matter.water == 0 && a.dryMass == 0 && b.matter.water == 0 && b.dryMass == 0 then none
  else if fluidObstacle height width upper a || fluidObstacle height width lower b then none
  else
    let hA := thermalEnergy height width upper a
    let hB := thermalEnergy height width lower b
    let liqA := liquidMatterFromInternalEnergy a hA
    let liqB := liquidMatterFromInternalEnergy b hB
    let lvA := referenceLiquidVolume liqA
    let lvB := referenceLiquidVolume liqB
    let gvB := cellVolume-min cellVolume lvB
    let vapB := if b.matter.water == 0 then 0 else vaporWaterFromEnthalpy b hB
    -- Case 1: Liquid in upper cell settles into gas space in lower cell while gas/steam rises
    -- (including buoyant steam bubbles rising through a boiling liquid column).
    if lvA > 0 && (gvB > cellVolume/200 || (vapB > 2000 && gvB > 0)) then
      let dv := min (cellVolume/5) (min lvA gvB)
      let downMix := liquidRequest liqA dv
      let upGasFrac := min cellVolume (dv*cellVolume/max 1 gvB)
      let upVap := if vapB > 2000 then max (scaleAmount vapB upGasFrac) (vapB/4) else scaleAmount vapB upGasFrac
      let upMix : Mixture := {
        water := upVap,
        oxygen := scaleAmount b.matter.oxygen upGasFrac,
        nitrogen := scaleAmount b.matter.nitrogen upGasFrac,
        carbonDioxide := scaleAmount b.matter.carbonDioxide upGasFrac,
        hydrogen := scaleAmount b.matter.hydrogen upGasFrac,
        methane := scaleAmount b.matter.methane upGasFrac,
        carbonMonoxide := scaleAmount b.matter.carbonMonoxide upGasFrac }
      let pa := requestedPortion a.matter downMix
      let pb := requestedPortion b.matter upMix
      let baseA := makeParticle pa.moved 0
      let baseB := makeParticle pb.moved 0
      if baseA.mass == 0 && baseB.mass == 0 then none
      else
        let tA := temperatureFromEnthalpy a hA
        let tB := temperatureFromEnthalpy b hB
        let qa := phasePacketFrom height width upper lower a baseA 0 baseA.matter.water baseA.matter.iron baseA.matter.silica tA 0 0
        let qb := phasePacketFrom height width lower upper b baseB baseB.matter.water 0 0 0 tB 0 0
        let raw := portionEditCached a b qa qb pa pb rfl rfl
        let safe := safePair height width upper lower a b raw
        let f := equilibriumUpdate height width upper safe.first
        let s := equilibriumUpdate height width lower safe.second
        some ⟨f, s, by
            have hf : atoms f.matter = atoms safe.first.matter := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            have hs : atoms s.matter = atoms safe.second.matter := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            rw [hf,hs]; exact safe.atoms_eq,
          by
            have hf : f.energy = safe.first.energy := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            have hs : s.energy = safe.second.energy := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            rw [hf,hs]; exact safe.energy_eq⟩
    -- Case 2: Boiling vapor in lower liquid cell escapes upward into pure gas cell above.
    else if lvA == 0 && lvB > 0 && vapB > 2000 then
      let upW := max 1 (vapB/4)
      let upMix : Mixture := {water := upW}
      let pb := requestedPortion b.matter upMix
      let baseB := makeParticle pb.moved 0
      if baseB.mass == 0 then none
      else
        let tB := temperatureFromEnthalpy b hB
        let qb := phasePacketFrom height width lower upper b baseB baseB.matter.water 0 0 0 tB 0 0
        let emptyP := makeParticle {} 0
        let raw := portionEditCached a b emptyP qb (emptyPortion a.matter) pb rfl rfl
        let safe := safePair height width upper lower a b raw
        let f := equilibriumUpdate height width upper safe.first
        let s := equilibriumUpdate height width lower safe.second
        some ⟨f, s, by
            have hf : atoms f.matter = atoms safe.first.matter := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            have hs : atoms s.matter = atoms safe.second.matter := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            rw [hf,hs]; exact safe.atoms_eq,
          by
            have hf : f.energy = safe.first.energy := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            have hs : s.energy = safe.second.energy := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            rw [hf,hs]; exact safe.energy_eq⟩
    -- Case 3: Immiscible liquid buoyancy separation (heavy liquid down, light liquid up).
    else if lvA > cellVolume/20 && lvB > cellVolume/20 then
      let (downMix, upMix) : Mixture × Mixture :=
        -- Molten iron or lava sinks below water or oil
        if (liqA.iron > 0 || liqA.silica > 0) && (liqB.water > 0 || liqB.oil > 0) then
          let heavyA : Mixture := {iron := liqA.iron, silica := liqA.silica}
          let lightB : Mixture := {water := liqB.water, oil := liqB.oil}
          let dv := min (cellVolume/10) (min (referenceLiquidVolume heavyA) (referenceLiquidVolume lightB))
          (liquidRequest heavyA dv, liquidRequest lightB dv)
        -- Water sinks below oil
        else if liqA.water > 0 && liqB.oil > 0 then
          let waterA : Mixture := {water := liqA.water, acid := liqA.acid, salt := liqA.salt}
          let oilB : Mixture := {oil := liqB.oil}
          let dv := min (cellVolume/10) (min (referenceLiquidVolume waterA) (referenceLiquidVolume oilB))
          (liquidRequest waterA dv, liquidRequest oilB dv)
        else ({}, {})
      let pa := requestedPortion a.matter downMix
      let pb := requestedPortion b.matter upMix
      let baseA := makeParticle pa.moved 0
      let baseB := makeParticle pb.moved 0
      if baseA.mass == 0 || baseB.mass == 0 then none
      else
        let tA := temperatureFromEnthalpy a hA
        let tB := temperatureFromEnthalpy b hB
        let qa := phasePacketFrom height width upper lower a baseA 0 baseA.matter.water baseA.matter.iron baseA.matter.silica tA 0 0
        let qb := phasePacketFrom height width lower upper b baseB 0 baseB.matter.water baseB.matter.iron baseB.matter.silica tB 0 0
        let raw := portionEditCached a b qa qb pa pb rfl rfl
        let safe := safePair height width upper lower a b raw
        let f := equilibriumUpdate height width upper safe.first
        let s := equilibriumUpdate height width lower safe.second
        some ⟨f, s, by
            have hf : atoms f.matter = atoms safe.first.matter := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            have hs : atoms s.matter = atoms safe.second.matter := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact congrArg atoms (flash_equilibrium_preserves_every_molecule _ _)
            rw [hf,hs]; exact safe.atoms_eq,
          by
            have hf : f.energy = safe.first.energy := by
              dsimp [f,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            have hs : s.energy = safe.second.energy := by
              dsimp [s,equilibriumUpdate]; split; rfl; exact flash_equilibrium_preserves_total_energy _ _
            rw [hf,hs]; exact safe.energy_eq⟩
    else none

@[noinline] def phaseSlipStep : Physics width height Unit := do
  for y' in [:height-1] do
    let y := height-2-y'
    let row := y*width
    for x in [:width] do
      let upper := row+x
      let lower := upper+width
      Physics.pairOpt upper lower (phaseSlipEdit height width upper lower)

end Sand2
