import Sand2.LiquidVolume
import Sand2.FluidNumerics

namespace Sand2
open Chemistry

/-- The low-Mach mixture uses a rounded 2.2 GPa liquid bulk modulus. Pressure
    is millipascals; reference volume is at atmospheric pressure. -/
def liquidBulkModulus : Nat := 2200000000000

def occupiedLiquidVolume (height width i : Nat) (p : Particle) : Nat :=
  let lv := liquidVolume height width i p
  if lv == 0 then 0
  else lv*liquidBulkModulus/(liquidBulkModulus+p.mechanicalPressure-101325000)

/-- A solid skeleton is impermeable at this resolution. Sub-resolution reaction
    dust can be carried by the fluid; macroscopic grains have their own mechanics. -/
def fluidObstacle (height width i : Nat) (p : Particle) : Bool :=
  if p.anchored then true else if p.matter.water == 0 && p.dryMass == 0 then false
  else
    let lm := Chemistry.mass (liquidMatter height width i p)
    let cm := condensedMass height width i p
    cm > lm+100000000 && cm-lm > lm

def gasFreeVolume (height width i : Nat) (p : Particle) : Nat :=
  if p.anchored then 0 else if p.matter.water == 0 && p.dryMass == 0 then cellVolume
  else if fluidObstacle height width i p then 0 else cellVolume-occupiedLiquidVolume height width i p

def volumeGasPressure (height width i : Nat) (p : Particle) : Int :=
  idealGasPressure (gasCount height width i p) (temperature height width i p)*cellVolume/
    max 1 (gasFreeVolume height width i p)

theorem gas_free_volume_bounded (p : Particle) : gasFreeVolume height width i p <= cellVolume := by
  dsimp only [gasFreeVolume]
  split
  · omega
  · split
    · omega
    · split <;> omega

/-- Dynamic viscosity in Pa s, with rounded fixed-temperature values. -/
def liquidViscosity (m : Mixture) : Float :=
  if m.silica > 0 then 200 else if m.iron > 0 then 0.006
  else if m.oil > m.water then 0.05 else 0.001

def gasGamma (height width i : Nat) (p : Particle) : Float :=
  let vapor := vaporWaterMoles height width i p
  let n := dryGasMoles p.matter+vapor
  let cv := gasCv p.matter+27686*vapor
  1+8314*floatNat n/floatNat (max 1 cv)

/-- Exact liquid density equation of state. The volume and pressure units give
    B/cellVolume = 220, so the pure-liquid branch needs no floating-point root. -/
def liquidReferencePressure (volume : Nat) : Nat := volume*220+101325000-liquidBulkModulus

/-- Positive root of Vliquid(P)+nRT/P=Vcell, evaluated in a cancellation-safe
    form. Gas-free liquid uses the exact integer branch above. -/
def mixtureEOSPressure (referenceFraction gasFullCellPressure : Float) : Float :=
  let a := (2200000000-101325 : Float)
  let b := a-2200000000*referenceFraction-gasFullCellPressure
  let c := gasFullCellPressure*a
  let discriminant := (b*b+4*c).sqrt
  if b >= 0 then 2*c/floatMax 0.000000000000000001 (b+discriminant)
  else (discriminant-b)/2

def quantizedLiquidPressure (volume previous : Nat) : Nat :=
  let exact := liquidReferencePressure volume
  if previous <= exact+40000 ∧ exact <= previous+40000 then previous else exact

theorem quantized_pressure_deviation_bounded (volume previous : Nat) :
    quantizedLiquidPressure volume previous <= liquidReferencePressure volume+40000 ∧
    liquidReferencePressure volume <= quantizedLiquidPressure volume previous+40000 := by
  dsimp only [quantizedLiquidPressure]
  split <;> omega

theorem quantized_liquid_volume_bounded (volume previous : Nat) :
    volume*liquidBulkModulus/(liquidBulkModulus+quantizedLiquidPressure volume previous-101325000) <= cellVolume+200 := by
  have positive : 0 < liquidBulkModulus+quantizedLiquidPressure volume previous-101325000 := by
    dsimp [liquidBulkModulus]
    omega
  apply Nat.le_of_lt_succ
  apply (Nat.div_lt_iff_lt_mul positive).2
  have bound := quantized_pressure_deviation_bounded volume previous
  dsimp [liquidBulkModulus,liquidReferencePressure,cellVolume] at *
  omega

/-- Mechanical closure uses the complete liquid/gas inventory at one common
    internal energy. Pure gas and pure liquid have exact integer branches. -/
def mechanicalEOSPressure (reference gasMoles : Nat) (t : Int) : Nat :=
  if reference == 0 then (idealGasPressure gasMoles t).toNat
  else if gasMoles == 0 then liquidReferencePressure reference
  else
    let gasPressure := floatInt (idealGasPressure gasMoles t)/1000
    (finiteClamp 0 1000000000000 (mixtureEOSPressure (floatNat reference/floatNat cellVolume) gasPressure)*1000).toUInt64.toNat

def mechanicalPressureFromInternalEnergy (p : Particle) (h : Int) : Nat :=
  let vapor := vaporWaterFromEnthalpy p h
  let gas := dryGasMoles p.matter+vapor
  mechanicalEOSPressure (referenceLiquidVolume (liquidMatterFromInternalEnergy p h)) gas (temperatureFromEnthalpy p h)

structure FluidGeometry where
  width : Nat
  height : Nat
  active : Array Bool
  fill : FloatArray
  density : FloatArray
  viscosity : FloatArray
  vx : FloatArray
  vy : FloatArray
  pressure : FloatArray
  compressibility : FloatArray

@[always_inline, inline] def fieldBool (a : Array Bool) (i : Nat) : Bool := boolAt a i

/-- Gas and liquid share the pressure solve and velocity field. This transmits
    pressure work and displaces air through its own connected space; air is not
    swapped backward through a water-filled passage. -/
@[noinline] def fluidGeometry (w : World width height) : FluidGeometry := Id.run do
  let n := width*height
  let mut active := Array.replicate n false
  let mut fill := floats n
  let mut density := floats n 1
  let mut viscosity := floats n 0.000018
  let mut vx := floats n
  let mut vy := floats n
  let mut pressure := floats n
  let mut compressibility := floats n
  for i in [:n] do
    let p := read w i
    if p.anchored then continue
    let h := thermalEnergy height width i p
    if p.matter.water == 0 && p.dryMass == 0 then
      active := active.set! i true
      let moles := dryGasMoles p.matter
      let priorNat := if moles == 0 then quantizedLiquidPressure 0 p.mechanicalPressure
        else (idealGasPressure moles (h/max 1 p.capacity)).toNat
      let prior := finiteClamp 0 1000000000000 (floatNat priorNat/1000)
      density := density.set! i (finiteClamp 0.001 30000 (floatNat p.mass/1000000))
      if p.px != 0 then vx := vx.set! i (finiteClamp (-3) 3 (floatInt p.vx/1000000))
      if p.py != 0 then vy := vy.set! i (finiteClamp (-3) 3 (floatInt p.vy/1000000))
      pressure := pressure.set! i prior
      let gamma := 1+8314*floatNat moles/floatNat (max 1 (gasCv p.matter))
      compressibility := compressibility.set! i (1/(gamma*floatMax 101325 prior))
      continue
    let liquid := liquidMatterFromInternalEnergy p h
    let vapor := vaporWaterFromEnthalpy p h
    let cm := p.dryMass+18*(p.matter.water-vapor)
    let lm := Chemistry.mass liquid
    if cm > lm+100000000 && cm-lm > lm then continue
    active := active.set! i true
    let reference := referenceLiquidVolume liquid
    let referenceFraction := floatNat reference/floatNat cellVolume
    let moles := dryGasMoles p.matter+vapor
    let priorNat := if moles == 0 then quantizedLiquidPressure reference p.mechanicalPressure
      else mechanicalEOSPressure reference moles (temperatureFromEnthalpy p h)
    let prior := finiteClamp 0 1000000000000 (floatNat priorNat/1000)
    let fraction := finiteClamp 0 1 (referenceFraction*2200000000/(2200000000+prior-101325))
    fill := fill.set! i fraction
    density := density.set! i (finiteClamp 0.001 30000 (floatNat p.mass/1000000))
    viscosity := viscosity.set! i (fraction*liquidViscosity liquid+(1-fraction)*0.000018)
    if p.px != 0 then vx := vx.set! i (finiteClamp (-3) 3 (floatInt p.vx/1000000))
    if p.py != 0 then vy := vy.set! i (finiteClamp (-3) 3 (floatInt p.vy/1000000))
    pressure := pressure.set! i prior
    let gamma := 1+8314*floatNat moles/floatNat (max 1 (gasCv p.matter+27686*vapor))
    let beta := fraction/2200000000+(1-fraction)/(gamma*floatMax 101325 prior)
    compressibility := compressibility.set! i beta
  return {width,height,active,fill,density,viscosity,vx,vy,pressure,compressibility}

def harmonic (a b : Float) : Float := 2*a*b/floatMax 0.000000000001 (a+b)

/-- Backward-Euler viscous momentum diffusion in a variable-density mixture.
    Solid faces have no slip; the pressure projection supplies wall impulses. -/
@[noinline] def viscositySystem (g : FluidGeometry) (dt : Float) (vertical : Bool) : PressureSystem := Id.run do
  let w := g.width
  let h := g.height
  let n := w*h
  let mut right := floats n
  let mut down := floats n
  let mut diagonal := floats n
  let mut rhs := floats n
  for y in [:h] do
    let row := y*w
    for x in [:w] do
      let i := row+x
      if !fieldBool g.active i then continue
      let mu := floatAt g.viscosity i
      let rho := floatAt g.density i
      let wall := 2*mu*dt/0.0001
      let cR := if x+1 < w && fieldBool g.active (i+1) then harmonic mu (floatAt g.viscosity (i+1))*dt/0.0001 else wall
      let cL := if x > 0 && fieldBool g.active (i-1) then harmonic mu (floatAt g.viscosity (i-1))*dt/0.0001 else wall
      let cD := if y+1 < h && fieldBool g.active (i+w) then harmonic mu (floatAt g.viscosity (i+w))*dt/0.0001 else wall
      let cU := if y > 0 && fieldBool g.active (i-w) then harmonic mu (floatAt g.viscosity (i-w))*dt/0.0001 else wall
      if x+1 < w then right := right.set! i cR
      if y+1 < h then down := down.set! i cD
      diagonal := diagonal.set! i (rho+cR+cL+cD+cU)
      rhs := rhs.set! i (rho*(if vertical then floatAt g.vy i else floatAt g.vx i))
  return {width := w,height := h,unknown := g.active,diagonal,right,down,rhs,mask_eq := rfl}

def fluidFace (g : FluidGeometry) (i j : Nat) : Float :=
  if fieldBool g.active i && fieldBool g.active j then
    2/floatMax 0.001 (floatAt g.density i+floatAt g.density j)
  else 0

structure FluidVelocity where
  u : FloatArray
  v : FloatArray
  rawU : FloatArray
  rawV : FloatArray
  cellU : FloatArray
  cellV : FloatArray
  pressure : FloatArray
  residual : Float
  iterations : Nat

private def maxAbsActive (active : Array Bool) (a : FloatArray) (n : Nat) : Nat → Float → Float
  | i, acc =>
    if i >= n then acc
    else
      let acc' := if fieldBool active i then floatMax acc (floatAbs (floatAt a i)) else acc
      maxAbsActive active a n (i+1) acc'
termination_by i _ => n-i

/-- Implicit acoustic/pressure correction with mixture compressibility. Liquid
    approaches incompressibility; gas can compress in a sealed headspace. -/
@[noinline] def projectFluid (g : FluidGeometry) (dt : Float) : FluidVelocity := Id.run do
  let w := g.width
  let h := g.height
  let n := w*h
  let hasVx := maxAbsActive g.active g.vx n 0 0 > 0
  let hasVy := maxAbsActive g.active g.vy n 0 0 > 0
  let (ux, vy) := if !hasVx && !hasVy then (floats n, floats n) else Id.run do
    let sysX := viscositySystem g dt false
    let factors := pressureFactorData sysX
    let ux := if !hasVx then floats n else (pressureSolvePrepared sysX factors g.vx false 128 0.00000001).values
    let vy := if !hasVy then floats n else Id.run do
      let mut rhsY := floats n
      for i in [:n] do
        if fieldBool g.active i then rhsY := rhsY.set! i (floatAt g.density i*floatAt g.vy i)
      let sysY : PressureSystem := {sysX with rhs := rhsY}
      return (pressureSolvePrepared sysY factors g.vy false 128 0.00000001).values
    return (ux, vy)
  let mut cellV := floats n
  let mut right := floats n
  let mut down := floats n
  let mut rawU := floats n
  let mut rawV := floats n
  let mut u := floats n
  let mut v := floats n
  let invDx := dt/0.01
  let gdt := 9.81*dt
  let viscScale := 2*dt/0.0001
  for y in [:h] do
    let row := y*w
    for x in [:w] do
      let i := row+x
      let actI := fieldBool g.active i
      let effRhoI := if actI then floatAt g.density i+viscScale*floatAt g.viscosity i else 0
      if actI then cellV := cellV.set! i (floatAt vy i+gdt)
      if x+1 < w then
        let j := i+1
        let actJ := fieldBool g.active j
        if actI || actJ then
          let effRhoJ := if actJ then floatAt g.density j+viscScale*floatAt g.viscosity j else 0
          let coeff := if actI && actJ then 2/floatMax 0.001 (effRhoI+effRhoJ) else 0
          right := right.set! i coeff
          let speed := if actI && actJ then (floatAt ux i+floatAt ux j)/2
            else if actI then floatAt ux i else floatAt ux j
          rawU := rawU.set! i speed
          if coeff > 0 then u := u.set! i (speed-invDx*coeff*(floatAt g.pressure j-floatAt g.pressure i))
      if y+1 < h then
        let j := i+w
        let actJ := fieldBool g.active j
        if actI || actJ then
          let effRhoJ := if actJ then floatAt g.density j+viscScale*floatAt g.viscosity j else 0
          let coeff := if actI && actJ then 2/floatMax 0.001 (effRhoI+effRhoJ) else 0
          down := down.set! i coeff
          let speed := (if actI && actJ then (floatAt vy i+floatAt vy j)/2
            else if actI then floatAt vy i else floatAt vy j)+gdt
          rawV := rawV.set! i speed
          if coeff > 0 then v := v.set! i (speed-invDx*coeff*(floatAt g.pressure j-floatAt g.pressure i))
  let mut diagonal := floats n
  let mut rhs := floats n
  let dt2 := dt*dt
  for y in [:h] do
    let row := y*w
    for x in [:w] do
      let i := row+x
      if !fieldBool g.active i then continue
      let left := if x > 0 then floatAt right (i-1) else 0
      let up := if y > 0 then floatAt down (i-w) else 0
      let divergence := floatAt u i-(if x > 0 then floatAt u (i-1) else 0)+
        floatAt v i-(if y > 0 then floatAt v (i-w) else 0)
      diagonal := diagonal.set! i (floatAt right i+left+floatAt down i+up+floatAt g.compressibility i*0.0001/dt2)
      rhs := rhs.set! i (-divergence*0.01/dt)
  let system : PressureSystem := {
    width := w
    height := h
    unknown := g.active
    diagonal,right,down,rhs,mask_eq := rfl }
  let mut lower := floats n
  for i in [:n] do lower := lower.set! i (-floatAt g.pressure i)
  let solution := boundedPressureSolve system lower
  let mut pressure := g.pressure
  for y in [:h] do
    let row := y*w
    for x in [:w] do
      let i := row+x
      if fieldBool g.active i then pressure := pressure.set! i (floatAt g.pressure i+floatAt solution.values i)
      if x+1 < w && floatAt right i > 0 then
        u := u.set! i (finiteClamp (-3) 3 (floatAt u i-invDx*floatAt right i*(floatAt solution.values (i+1)-floatAt solution.values i)))
      if y+1 < h && floatAt down i > 0 then
        v := v.set! i (finiteClamp (-3) 3 (floatAt v i-invDx*floatAt down i*(floatAt solution.values (i+w)-floatAt solution.values i)))
  return {
    u := u
    v := v
    rawU := rawU
    rawV := rawV
    cellU := ux
    cellV := cellV
    pressure := pressure
    residual := solution.residual/floatMax 1 (pressureRhsMagnitude system)
    iterations := solution.iterations }

theorem pure_liquid_eos_respects_cell_volume (volume : Nat) :
    volume*liquidBulkModulus/(liquidBulkModulus+liquidReferencePressure volume-101325000) <= cellVolume := by
  have positive : 0 < liquidBulkModulus+liquidReferencePressure volume-101325000 := by
    dsimp [liquidBulkModulus,liquidReferencePressure]
    omega
  apply Nat.le_of_lt_succ
  apply (Nat.div_lt_iff_lt_mul positive).2
  dsimp [liquidBulkModulus,liquidReferencePressure,cellVolume]
  omega


end Sand2
