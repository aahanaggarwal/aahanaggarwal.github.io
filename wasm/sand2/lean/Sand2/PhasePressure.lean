import Sand2.LiquidField
import Sand2.Bracketing

namespace Sand2
open Chemistry

/-- Fixed-inventory, fixed-energy and fixed-volume phase closure. The trial
    water partial pressure sets a fine saturation point; the EOS determines the
    total mechanical pressure from the resulting vapor and liquid inventories. -/
def predictedFlashPartialPressure (p : Particle) (h : Int) (candidate : Nat) : Nat :=
  let q := atPressure p candidate
  let vapor := vaporWaterFromEnthalpy q h
  let gas := dryGasMoles q.matter+vapor
  mechanicalPressureFromInternalEnergy q h*vapor/max 1 gas

def flashPressureSearch (p : Particle) (h : Int) : Nat :=
  let bracket : Bracket := ⟨0,maximumSaturationPressure,Nat.zero_le _⟩
  (refineBracket (fun pressure => pressure < predictedFlashPartialPressure p h pressure) 32 bracket).hi

theorem flash_search_pressure_bounded (p : Particle) (h : Int) :
    flashPressureSearch p h <= maximumSaturationPressure :=
  (refinement_stays_inside _ _ _).2

theorem flash_search_cannot_overproduce_vapor (p : Particle) (h : Int)
    (domain : predictedFlashPartialPressure p h maximumSaturationPressure <= maximumSaturationPressure) :
    predictedFlashPartialPressure p h (flashPressureSearch p h) <= flashPressureSearch p h := by
  let below := fun pressure => decide (pressure < predictedFlashPartialPressure p h pressure)
  have upper : below maximumSaturationPressure = false := by
    simp only [below,decide_eq_false_iff_not]
    omega
  have safe := refinement_retains_false_upper below 32 ⟨0,maximumSaturationPressure,Nat.zero_le _⟩ upper
  change decide (flashPressureSearch p h < predictedFlashPartialPressure p h (flashPressureSearch p h)) = false at safe
  simp only [decide_eq_false_iff_not] at safe
  omega

theorem no_vapor_below_boiling (p : Particle) (h : Int) (cold : h < (waterDiagram p).boilStart) :
    vaporWaterFromEnthalpy p h = 0 := by
  unfold vaporWaterFromEnthalpy
  split
  · rfl
  · simpa only [phase_fraction_fast_matches_reference] using phase_fraction_zero_below_start _ _ _ _ (waterDiagram p).order₃ cold

theorem reapplying_current_phase_pressure_changes_nothing (p : Particle) :
    atPressure p p.phasePressure = p := by
  cases p
  simp_all [atPressure]

/-- Pressure-independent invariants hoisted out of the flash bisection search. -/
private structure FlashContext where
  water : Nat
  dryGas : Nat
  fusion : Nat
  liqCap : Nat
  vapRef : Nat
  vapCap : Nat
  iceCap : Int
  dryCap : Int
  baseLiqVol : Nat
  soluteVol : Nat
  mineralTemp : Option Int
  hAdj : Int

private def makeFlashContext (p : Particle) (h : Int) : FlashContext :=
  let water := p.matter.water
  let dryGas := dryGasMoles p.matter
  let fusion := waterFusion p
  let liqCap := liquidCapacity p
  let vapRef := vaporReference p
  let vapCap := vaporCapacity p
  let iceCap : Int := max 1 ((water*18*2100+p.capacity.toNat : Nat) : Int)
  let dryCap : Int := max 1 p.capacity
  let moltenSilica := if p.matter.silica == 0 then 0
    else phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h
  let moltenIron := if p.matter.iron == 0 then 0
    else phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h
  let baseLiqVol := 175*p.matter.oil+273*moltenSilica+80*moltenIron
  let soluteVol := 178*p.matter.acid+166*p.matter.salt+510*p.matter.calciumChloride+
    400*p.matter.ironChloride+480*p.matter.nitrate+550*p.matter.sulfide
  let (mineralTemp, hAdj) :=
    if p.matter.iron == 0 && p.matter.silica == 0 then (none, h)
    else
      let iron := ironDiagram p
      let silica := silicaDiagram p
      if h >= silica.meltEnd then (none, h-(ironFusion p : Int)-(silicaFusion p : Int))
      else if h >= silica.meltStart then (some 170000, h)
      else if h >= iron.meltEnd then (none, h-(ironFusion p : Int))
      else if h >= iron.meltStart then (some 153800, h)
      else (none, h)
  {water,dryGas,fusion,liqCap,vapRef,vapCap,iceCap,dryCap,baseLiqVol,soluteVol,mineralTemp,hAdj}

private def predictedFlashAtFine (ctx : FlashContext) (h : Int) (bf : Nat) : Nat :=
  if ctx.water == 0 then 0
  else
    let boilStart := ctx.fusion+ctx.liqCap*bf/10000
    if h < (boilStart : Int) then 0
    else
      let boilEnd := max boilStart (ctx.vapRef+ctx.vapCap*bf/10000)
      let vapor := phaseFractionFast ctx.water boilStart boilEnd h
      if vapor == 0 then 0
      else
        let liqWater := ctx.water-vapor
        let refVol := 180*liqWater+ctx.baseLiqVol+(if liqWater > 0 then ctx.soluteVol else 0)
        let gas := ctx.dryGas+vapor
        let temp := match ctx.mineralTemp with
          | some t => t
          | none =>
            if ctx.hAdj < 0 then ctx.hAdj/ctx.iceCap
            else if ctx.hAdj < (ctx.fusion : Int) then 0
            else if ctx.hAdj < (boilStart : Int) then (ctx.hAdj-(ctx.fusion : Int))/max 1 (ctx.liqCap : Int)
            else if ctx.hAdj < (boilEnd : Int) then ((bf/10000 : Nat) : Int)
            else (ctx.hAdj-(ctx.vapRef : Int))/max 1 (ctx.vapCap : Int)
        mechanicalEOSPressure refVol gas temp*vapor/max 1 gas

private theorem predicted_flash_at_fine_matches (p : Particle) (h : Int) (candidate : Nat) :
    predictedFlashAtFine (makeFlashContext p h) h (saturationTemperatureFine candidate) =
      predictedFlashPartialPressure p h candidate := by
  unfold predictedFlashAtFine makeFlashContext predictedFlashPartialPressure
  dsimp only
  by_cases dry : p.matter.water = 0
  · simp [dry,atPressure,vaporWaterFromEnthalpy]
  · have dryB : (p.matter.water == 0) = false := by simp [dry]
    simp only [dryB,Bool.false_eq_true,↓reduceIte]
    let bf := saturationTemperatureFine candidate
    let boilStart := waterFusion p+liquidCapacity p*bf/10000
    let boilEnd := max boilStart (vaporReference p+vaporCapacity p*bf/10000)
    have vapEq : vaporWaterFromEnthalpy (atPressure p candidate) h =
        phaseFractionFast p.matter.water boilStart boilEnd h := by
      unfold vaporWaterFromEnthalpy
      have dryQ : ((atPressure p candidate).matter.water == 0) = false := dryB
      simp only [dryQ,Bool.false_eq_true,↓reduceIte]
      rfl
    by_cases cold : h < (boilStart : Int)
    · have zeroVap : phaseFractionFast p.matter.water boilStart boilEnd h = 0 := by
        unfold phaseFractionFast
        have notHot : ¬h >= (boilEnd : Int) := by dsimp [boilEnd]; omega
        have leStart : h <= (boilStart : Int) := by omega
        simp only [dryB,Bool.false_eq_true,↓reduceIte,notHot,leStart]
      have cold' : h < (waterFusion p+liquidCapacity p*saturationTemperatureFine candidate/10000 : Nat) := cold
      simp only [cold',↓reduceIte,vapEq,zeroVap,Nat.mul_zero,Nat.zero_div]
    · have cold' : ¬h < (waterFusion p+liquidCapacity p*saturationTemperatureFine candidate/10000 : Nat) := cold
      simp only [cold',↓reduceIte]
      by_cases zVap : phaseFractionFast p.matter.water boilStart boilEnd h = 0
      · change (if (phaseFractionFast p.matter.water boilStart boilEnd h == 0) = true then 0 else _) = _
        simp only [vapEq,zVap,beq_self_eq_true,↓reduceIte,Nat.mul_zero,Nat.zero_div]
      · have zVapB : (phaseFractionFast p.matter.water boilStart boilEnd h == 0) = false := by simp [zVap]
        change (if (phaseFractionFast p.matter.water boilStart boilEnd h == 0) = true then 0 else _) = _
        simp only [zVapB,Bool.false_eq_true,↓reduceIte]
        have notMelt : ¬h < (waterFusion p : Int) := by dsimp [boilStart] at cold; omega
        have refEq : referenceLiquidVolume (liquidMatterFromInternalEnergy (atPressure p candidate) h) =
            180*(p.matter.water-phaseFractionFast p.matter.water boilStart boilEnd h)+
              (175*p.matter.oil+
                273*(if p.matter.silica == 0 then 0 else phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h)+
                80*(if p.matter.iron == 0 then 0 else phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h))+
              (if p.matter.water-phaseFractionFast p.matter.water boilStart boilEnd h > 0 then
                178*p.matter.acid+166*p.matter.salt+510*p.matter.calciumChloride+
                  400*p.matter.ironChloride+480*p.matter.nitrate+550*p.matter.sulfide else 0) := by
          have siEq : (if p.matter.silica == 0 then 0 else phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h) =
              phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h := by
            split
            · rename_i hs; simp only [beq_iff_eq] at hs; simp [hs,phaseFractionFast]
            · rfl
          have feEq : (if p.matter.iron == 0 then 0 else phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h) =
              phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h := by
            split
            · rename_i hf; simp only [beq_iff_eq] at hf; simp [hf,phaseFractionFast]
            · rfl
          rw [siEq,feEq]
          have liqW : liquidWaterFromInternalEnergy (atPressure p candidate) h =
              p.matter.water-phaseFractionFast p.matter.water boilStart boilEnd h := by
            unfold liquidWaterFromInternalEnergy
            have dryQ : ((atPressure p candidate).matter.water == 0) = false := dryB
            have notMeltQ : ¬h < (waterDiagram (atPressure p candidate)).meltEnd := notMelt
            simp only [dryQ,Bool.false_eq_true,↓reduceIte,notMeltQ,vapEq]
            rfl
          have dryQ : ((atPressure p candidate).matter.water == 0 && (atPressure p candidate).dryMass == 0) = false := by
            simp [atPressure,dryB]
          simp only [liquidMatterFromInternalEnergy,dryQ,Bool.false_eq_true,↓reduceIte,
            rawLiquidMatterFromInternalEnergy,liqW]
          change referenceLiquidVolume _ = _
          dsimp [referenceLiquidVolume,atPressure,ironDiagram,silicaDiagram,vaporReference,vaporCapacity,ironFusion,silicaFusion]
          split <;> omega
        have waterTempEq : ∀ x : Int,
            (if x < 0 then x/max 1 ((p.matter.water*18*2100+p.capacity.toNat : Nat) : Int)
             else if x < (waterFusion p : Int) then 0
             else if x < (boilStart : Int) then (x-(waterFusion p : Int))/max 1 (liquidCapacity p : Int)
             else if x < (boilEnd : Int) then ((bf/10000 : Nat) : Int)
             else (x-(vaporReference p : Int))/max 1 (vaporCapacity p : Int)) =
            waterTemperatureFromInternalEnergy (atPressure p candidate) x := by
          intro x
          rw [← water_temperature_fast_matches_reference]
          unfold waterTemperatureFast
          have dryQ : ((atPressure p candidate).matter.water == 0) = false := dryB
          simp only [dryQ,Bool.false_eq_true,↓reduceIte]
          rfl
        let pair : Option Int × Int := if p.matter.iron == 0 && p.matter.silica == 0 then (none, h)
          else
            let iron := ironDiagram p
            let silica := silicaDiagram p
            if h >= silica.meltEnd then (none, h-(ironFusion p : Int)-(silicaFusion p : Int))
            else if h >= silica.meltStart then (some 170000, h)
            else if h >= iron.meltEnd then (none, h-(ironFusion p : Int))
            else if h >= iron.meltStart then (some 153800, h)
            else (none, h)
        have tempEq :
            (match pair.1 with
              | some t => t
              | none =>
                if pair.2 < 0 then pair.2/max 1 ((p.matter.water*18*2100+p.capacity.toNat : Nat) : Int)
                else if pair.2 < (waterFusion p : Int) then 0
                else if pair.2 < (boilStart : Int) then (pair.2-(waterFusion p : Int))/max 1 (liquidCapacity p : Int)
                else if pair.2 < (boilEnd : Int) then ((bf/10000 : Nat) : Int)
                else (pair.2-(vaporReference p : Int))/max 1 (vaporCapacity p : Int)) =
            temperatureFromEnthalpy (atPressure p candidate) h := by
          unfold temperatureFromEnthalpy
          have siEq : silicaDiagram (atPressure p candidate) = silicaDiagram p := rfl
          have feEq : ironDiagram (atPressure p candidate) = ironDiagram p := rfl
          have siF : silicaFusion (atPressure p candidate) = silicaFusion p := rfl
          have feF : ironFusion (atPressure p candidate) = ironFusion p := rfl
          change _ = if p.matter.iron == 0 && p.matter.silica == 0 then waterTemperatureFromInternalEnergy (atPressure p candidate) h else _
          by_cases noMin : p.matter.iron == 0 && p.matter.silica == 0
          · simp only [pair,noMin,↓reduceIte,waterTempEq]
          · simp only [pair,noMin,Bool.false_eq_true,↓reduceIte,siEq,feEq,siF,feF]
            by_cases h1 : h >= (silicaDiagram p).meltEnd
            · simp only [h1,↓reduceIte,waterTempEq]
            · by_cases h2 : h >= (silicaDiagram p).meltStart
              · simp only [h1,h2,↓reduceIte]
              · by_cases h3 : h >= (ironDiagram p).meltEnd
                · simp only [h1,h2,h3,↓reduceIte,waterTempEq]
                · by_cases h4 : h >= (ironDiagram p).meltStart
                  · simp only [h1,h2,h3,h4,↓reduceIte]
                  · simp only [h1,h2,h3,h4,↓reduceIte,waterTempEq]
        have mechEq : mechanicalPressureFromInternalEnergy (atPressure p candidate) h =
            mechanicalEOSPressure
              (180*(p.matter.water-phaseFractionFast p.matter.water boilStart boilEnd h)+
                (175*p.matter.oil+
                  273*(if p.matter.silica == 0 then 0 else phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h)+
                  80*(if p.matter.iron == 0 then 0 else phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h))+
                (if p.matter.water-phaseFractionFast p.matter.water boilStart boilEnd h > 0 then
                  178*p.matter.acid+166*p.matter.salt+510*p.matter.calciumChloride+
                    400*p.matter.ironChloride+480*p.matter.nitrate+550*p.matter.sulfide else 0))
              (dryGasMoles p.matter+phaseFractionFast p.matter.water boilStart boilEnd h)
              (temperatureFromEnthalpy (atPressure p candidate) h) := by
          unfold mechanicalPressureFromInternalEnergy
          rw [vapEq,refEq]
          rfl
        have gasEq : dryGasMoles (atPressure p candidate).matter = dryGasMoles p.matter := rfl
        rw [vapEq,mechEq,gasEq,← tempEq]

private def predictedFlashPartialPressureFast (p : Particle) (h : Int) (candidate : Nat) : Nat :=
  predictedFlashAtFine (makeFlashContext p h) h (saturationTemperatureFine candidate)

@[csimp] theorem compile_predicted_flash_fast :
    predictedFlashPartialPressure = predictedFlashPartialPressureFast := by
  funext p h candidate
  exact (predicted_flash_at_fine_matches p h candidate).symm

private theorem refine_all_false_lo : ∀ (n : Nat) (b : Bracket), b.lo = 0 →
    (refineBracket (fun _ => false) n b).lo = 0
  | 0, b, h => h
  | n+1, b, h => refine_all_false_lo n (tightenBracket (fun _ => false) b) (by
      unfold tightenBracket; dsimp only; split; exact h; simp [h])

private theorem refine_all_false_zero :
    (refineBracket (fun _ => false) 32 ⟨0,maximumSaturationPressure,Nat.zero_le _⟩).hi = 0 := by
  have lo := refine_all_false_lo 32 ⟨0,maximumSaturationPressure,Nat.zero_le _⟩ rfl
  have prec := refinement_precision (fun _ => false) 32 ⟨0,maximumSaturationPressure,Nat.zero_le _⟩
  have bound : (maximumSaturationPressure - 0) / 2^32 = 0 := by decide
  dsimp only at prec
  rw [lo,bound] at prec
  omega

private def flashRefineLoop (ctx : FlashContext) (h : Int) : Nat → Nat → Nat → Nat
  | 0, _, hi => hi
  | n+1, lo, hi =>
    if lo == hi then hi
    else
      let mid := lo+(hi-lo)/2
      if mid < predictedFlashAtFine ctx h (saturationTemperatureFine mid) then
        flashRefineLoop ctx h n (mid+1) hi
      else
        flashRefineLoop ctx h n lo mid

private theorem flash_refine_loop_matches (ctx : FlashContext) (h : Int) :
    ∀ (n : Nat) (b : Bracket),
      flashRefineLoop ctx h n b.lo b.hi =
        (refineBracket (fun pressure => pressure < predictedFlashAtFine ctx h (saturationTemperatureFine pressure)) n b).hi
  | 0, _ => rfl
  | n+1, b => by
    unfold flashRefineLoop refineBracket tightenBracket
    dsimp only
    by_cases same : b.lo = b.hi
    · simp only [same,beq_self_eq_true,↓reduceIte]
      have constHi : ∀ k (x : Bracket), x.lo = x.hi → (refineBracket (fun pressure => pressure < predictedFlashAtFine ctx h (saturationTemperatureFine pressure)) k x).hi = x.hi := by
        intro k
        induction k with
        | zero => intro x _; rfl
        | succ k ih =>
          intro x hx
          unfold refineBracket tightenBracket
          simp only [hx,↓reduceDIte]
          exact ih x hx
      exact (constHi n b same).symm
    · have sameB : (b.lo == b.hi) = false := by simp [same]
      simp only [sameB,Bool.false_eq_true,↓reduceIte,same]
      split
      · rename_i lt
        have ltB : decide (b.lo+(b.hi-b.lo)/2 < predictedFlashAtFine ctx h (saturationTemperatureFine (b.lo+(b.hi-b.lo)/2))) = true := by
          simp [lt]
        simp only [ltB,↓reduceIte]
        exact flash_refine_loop_matches ctx h n ⟨b.lo+(b.hi-b.lo)/2+1,b.hi,by have := b.ordered; omega⟩
      · rename_i nlt
        have ltB : decide (b.lo+(b.hi-b.lo)/2 < predictedFlashAtFine ctx h (saturationTemperatureFine (b.lo+(b.hi-b.lo)/2))) = false := by
          simp [nlt]
        simp only [ltB,Bool.false_eq_true,↓reduceIte]
        exact flash_refine_loop_matches ctx h n ⟨b.lo,b.lo+(b.hi-b.lo)/2,by omega⟩

def flashPressureSearchFast (p : Particle) (h : Int) : Nat :=
  if p.matter.water == 0 || h < (waterFusion p : Int) then 0
  else
    let ctx := makeFlashContext p h
    flashRefineLoop ctx h 32 0 maximumSaturationPressure

theorem flash_pressure_search_fast_matches_reference (p : Particle) (h : Int) :
    flashPressureSearchFast p h = flashPressureSearch p h := by
  unfold flashPressureSearchFast flashPressureSearch
  dsimp only
  split
  · rename_i cold
    have alwaysFalse : (fun pressure => decide (pressure < predictedFlashPartialPressure p h pressure)) = (fun _ => false) := by
      funext pressure
      rw [← predicted_flash_at_fine_matches]
      unfold predictedFlashAtFine makeFlashContext
      dsimp only
      simp only [Bool.or_eq_true,beq_iff_eq,decide_eq_true_eq] at cold
      cases cold with
      | inl dry => simp [dry]
      | inr below =>
        by_cases dry : p.matter.water = 0
        · simp [dry]
        · have dryB : (p.matter.water == 0) = false := by simp [dry]
          have ltBoil : h < (waterFusion p+liquidCapacity p*saturationTemperatureFine pressure/10000 : Nat) := by omega
          simp only [dryB,Bool.false_eq_true,↓reduceIte,ltBoil]
          simp
    rw [alwaysFalse]
    exact refine_all_false_zero.symm
  · rw [flash_refine_loop_matches (makeFlashContext p h) h 32 ⟨0,maximumSaturationPressure,Nat.zero_le _⟩]
    have fnEq : (fun pressure => decide (pressure < predictedFlashAtFine (makeFlashContext p h) h (saturationTemperatureFine pressure))) =
        (fun pressure => decide (pressure < predictedFlashPartialPressure p h pressure)) := by
      funext pressure
      rw [predicted_flash_at_fine_matches]
    rw [fnEq]

@[csimp] theorem compile_flash_pressure_search_fast : flashPressureSearch = flashPressureSearchFast := by
  funext p h
  exact (flash_pressure_search_fast_matches_reference p h).symm

private theorem flash_refine_loop_safe (ctx : FlashContext) (h : Int) :
    ∀ (n lo hi : Nat),
      predictedFlashAtFine ctx h (saturationTemperatureFine hi) <= hi →
      predictedFlashAtFine ctx h (saturationTemperatureFine (flashRefineLoop ctx h n lo hi)) <=
        flashRefineLoop ctx h n lo hi
  | 0, _, _, safe => safe
  | n+1, lo, hi, safe => by
    unfold flashRefineLoop
    split
    · exact safe
    · dsimp only
      split
      · exact flash_refine_loop_safe ctx h n _ hi safe
      · rename_i notLt
        exact flash_refine_loop_safe ctx h n lo _ (by omega)

private def flashBracketSearch (ctx : FlashContext) (h : Int) (curP curPred : Nat) : Nat :=
  if ctx.water == 0 || h < (ctx.fusion : Int) then 0
  else if curP <= maximumSaturationPressure && curPred <= curP then
    let lo := curP-min curP 65536
    if lo == 0 then flashRefineLoop ctx h 32 0 curP
    else if lo < predictedFlashAtFine ctx h (saturationTemperatureFine lo) then
      flashRefineLoop ctx h 17 lo curP
    else flashRefineLoop ctx h 32 0 lo
  else if curP < maximumSaturationPressure then
    let hi := min maximumSaturationPressure (curP+65536)
    if !(hi < predictedFlashAtFine ctx h (saturationTemperatureFine hi)) then
      flashRefineLoop ctx h 17 (curP+1) hi
    else flashRefineLoop ctx h 32 (hi+1) maximumSaturationPressure
  else flashRefineLoop ctx h 32 0 maximumSaturationPressure

private theorem flash_bracket_search_safe (p : Particle) (h : Int) (curP curPred : Nat)
    (curPredEq : curPred = predictedFlashAtFine (makeFlashContext p h) h (saturationTemperatureFine curP))
    (domain : predictedFlashPartialPressure p h maximumSaturationPressure <= maximumSaturationPressure) :
    predictedFlashPartialPressure p h (flashBracketSearch (makeFlashContext p h) h curP curPred) <=
      flashBracketSearch (makeFlashContext p h) h curP curPred := by
  let ctx := makeFlashContext p h
  have domainCtx : predictedFlashAtFine ctx h (saturationTemperatureFine maximumSaturationPressure) <= maximumSaturationPressure := by
    rwa [predicted_flash_at_fine_matches]
  suffices safe : predictedFlashAtFine ctx h (saturationTemperatureFine (flashBracketSearch ctx h curP curPred)) <=
      flashBracketSearch ctx h curP curPred by
    rwa [predicted_flash_at_fine_matches] at safe
  unfold flashBracketSearch
  split
  · rename_i cold
    simp only [Bool.or_eq_true,beq_iff_eq,decide_eq_true_eq] at cold
    unfold predictedFlashAtFine
    cases cold with
    | inl dry => simp [dry]
    | inr below =>
      by_cases dry : ctx.water = 0
      · simp [dry]
      · have dryB : (ctx.water == 0) = false := by simp [dry]
        have ltBoil : h < (ctx.fusion+ctx.liqCap*saturationTemperatureFine 0/10000 : Nat) := by omega
        simp only [dryB,Bool.false_eq_true,↓reduceIte,ltBoil,Nat.le_refl]
  · split
    · rename_i down
      simp only [Bool.and_eq_true,decide_eq_true_eq] at down
      have curSafe : predictedFlashAtFine ctx h (saturationTemperatureFine curP) <= curP := by
        rw [← curPredEq]; exact down.2
      dsimp only
      split
      · exact flash_refine_loop_safe ctx h 32 0 curP curSafe
      · split
        · exact flash_refine_loop_safe ctx h 17 _ curP curSafe
        · rename_i loSafe
          exact flash_refine_loop_safe ctx h 32 0 _ (by omega)
    · split
      · dsimp only
        split
        · rename_i hiSafe
          simp only [Bool.not_eq_true',decide_eq_false_iff_not] at hiSafe
          exact flash_refine_loop_safe ctx h 17 _ _ (by omega)
        · exact flash_refine_loop_safe ctx h 32 _ maximumSaturationPressure domainCtx
      · exact flash_refine_loop_safe ctx h 32 0 maximumSaturationPressure domainCtx

private def ctxVapor (ctx : FlashContext) (h : Int) (bf : Nat) : Nat :=
  if ctx.water == 0 then 0
  else
    let boilStart := ctx.fusion+ctx.liqCap*bf/10000
    if h < (boilStart : Int) then 0
    else phaseFractionFast ctx.water boilStart (max boilStart (ctx.vapRef+ctx.vapCap*bf/10000) : Nat) h

private theorem ctx_vapor_matches (p : Particle) (h : Int) (q : Particle)
    (sameMatter : q.matter = p.matter) (sameCap : q.capacity = p.capacity) :
    ctxVapor (makeFlashContext p h) h q.boilingFine = vaporWaterFromEnthalpy q h := by
  rw [← vapor_water_fast_matches_reference]
  unfold ctxVapor vaporWaterFast makeFlashContext waterBoilStart waterDiagram
  have hF : waterFusion p = waterFusion q := by simp [waterFusion,sameMatter]
  have hLC : liquidCapacity p = liquidCapacity q := by simp [liquidCapacity,sameMatter,sameCap]
  have hVR : vaporReference p = vaporReference q := by simp [vaporReference,sameMatter]
  have hVC : vaporCapacity p = vaporCapacity q := by simp [vaporCapacity,sameMatter,sameCap]
  simp only [sameMatter,hF,hLC,hVR,hVC]

private def ctxReferenceVolume (ctx : FlashContext) (h : Int) (vapor : Nat) : Nat :=
  let liqWater :=
    if ctx.water == 0 then 0
    else if h < (ctx.fusion : Int) then phaseFractionFast ctx.water 0 ctx.fusion h
    else ctx.water-vapor
  180*liqWater+ctx.baseLiqVol+(if liqWater > 0 then ctx.soluteVol else 0)

private theorem ctx_reference_volume_matches (p : Particle) (h : Int) (q : Particle)
    (sameMatter : q.matter = p.matter) (sameCap : q.capacity = p.capacity) :
    ctxReferenceVolume (makeFlashContext p h) h (vaporWaterFromEnthalpy q h) =
      referenceLiquidVolume (liquidMatterFromInternalEnergy q h) := by
  have hW : liquidWaterFromInternalEnergy q h =
      (if p.matter.water == 0 then 0
       else if h < (waterFusion p : Int) then phaseFractionFast p.matter.water 0 (waterFusion p) h
       else p.matter.water-vaporWaterFromEnthalpy q h) := by
    unfold liquidWaterFromInternalEnergy waterDiagram
    have hF : waterFusion q = waterFusion p := by simp [waterFusion,sameMatter]
    simp only [sameMatter,hF]
  unfold ctxReferenceVolume makeFlashContext
  dsimp only
  rw [← hW]
  by_cases allEmpty : (q.matter.water == 0 && q.dryMass == 0) = true
  · simp only [Bool.and_eq_true,beq_iff_eq] at allEmpty
    obtain ⟨h1,h2,h3,h4,h5,h6,h7,h8,h9,h10,h11,h12,h13,h14⟩ := zero_dry_mass_has_no_condensed_species q allEmpty.2
    have lW0 : liquidWaterFromInternalEnergy q h = 0 := by simp [liquidWaterFromInternalEnergy,allEmpty.1]
    simp only [liquidMatterFromInternalEnergy,allEmpty.1,allEmpty.2,beq_self_eq_true,Bool.and_self,↓reduceIte,
      referenceLiquidVolume,lW0,← sameMatter,h2,h4,h5,h6,h8,h9,h11,h12,h14]
    rfl
  · simp only [liquidMatterFromInternalEnergy,allEmpty,Bool.false_eq_true,↓reduceIte,rawLiquidMatterFromInternalEnergy]
    have siEq : (if p.matter.silica == 0 then 0 else phaseFractionFast p.matter.silica (silicaDiagram p).meltStart (silicaDiagram p).meltEnd h) =
        phaseFractionFast q.matter.silica (silicaDiagram q).meltStart (silicaDiagram q).meltEnd h := by
      have sd : silicaDiagram p = silicaDiagram q := by
        simp [silicaDiagram,vaporReference,vaporCapacity,ironFusion,silicaFusion,sameMatter,sameCap]
      rw [sd,← sameMatter]
      split
      · rename_i hs; simp only [beq_iff_eq] at hs; simp [hs,phaseFractionFast]
      · rfl
    have feEq : (if p.matter.iron == 0 then 0 else phaseFractionFast p.matter.iron (ironDiagram p).meltStart (ironDiagram p).meltEnd h) =
        phaseFractionFast q.matter.iron (ironDiagram q).meltStart (ironDiagram q).meltEnd h := by
      have id : ironDiagram p = ironDiagram q := by
        simp [ironDiagram,vaporReference,vaporCapacity,ironFusion,sameMatter,sameCap]
      rw [id,← sameMatter]
      split
      · rename_i hf; simp only [beq_iff_eq] at hf; simp [hf,phaseFractionFast]
      · rfl
    rw [siEq,feEq]
    dsimp only [referenceLiquidVolume]
    rw [sameMatter]
    split <;> omega

private def ctxTemperature (ctx : FlashContext) (bf : Nat) : Int :=
  match ctx.mineralTemp with
  | some t => t
  | none =>
    if ctx.water == 0 then ctx.hAdj/ctx.dryCap
    else if ctx.hAdj < 0 then ctx.hAdj/ctx.iceCap
    else if ctx.hAdj < (ctx.fusion : Int) then 0
    else
      let boilStart := ctx.fusion+ctx.liqCap*bf/10000
      if ctx.hAdj < (boilStart : Int) then (ctx.hAdj-(ctx.fusion : Int))/max 1 (ctx.liqCap : Int)
      else
        let boilEnd := max boilStart (ctx.vapRef+ctx.vapCap*bf/10000)
        if ctx.hAdj < (boilEnd : Int) then ((bf/10000 : Nat) : Int)
        else (ctx.hAdj-(ctx.vapRef : Int))/max 1 (ctx.vapCap : Int)

private theorem ctx_temperature_matches (p : Particle) (h : Int) (q : Particle)
    (sameMatter : q.matter = p.matter) (sameCap : q.capacity = p.capacity) :
    ctxTemperature (makeFlashContext p h) q.boilingFine = temperatureFromEnthalpy q h := by
  have waterTempEq : ∀ x : Int,
      (if p.matter.water == 0 then x/max 1 p.capacity
       else if x < 0 then x/max 1 ((p.matter.water*18*2100+p.capacity.toNat : Nat) : Int)
       else if x < (waterFusion p : Int) then 0
       else if x < (waterFusion p+liquidCapacity p*q.boilingFine/10000 : Nat) then (x-(waterFusion p : Int))/max 1 (liquidCapacity p : Int)
       else if x < (max (waterFusion p+liquidCapacity p*q.boilingFine/10000) (vaporReference p+vaporCapacity p*q.boilingFine/10000) : Nat) then ((q.boilingFine/10000 : Nat) : Int)
       else (x-(vaporReference p : Int))/max 1 (vaporCapacity p : Int)) =
      waterTemperatureFromInternalEnergy q x := by
    intro x
    rw [← water_temperature_fast_matches_reference]
    unfold waterTemperatureFast waterBoilStart
    have hF : waterFusion p = waterFusion q := by simp [waterFusion,sameMatter]
    have hLC : liquidCapacity p = liquidCapacity q := by simp [liquidCapacity,sameMatter,sameCap]
    have hVR : vaporReference p = vaporReference q := by simp [vaporReference,sameMatter]
    have hVC : vaporCapacity p = vaporCapacity q := by simp [vaporCapacity,sameMatter,sameCap]
    simp only [sameMatter,sameCap,hF,hLC,hVR,hVC]
    rfl
  unfold ctxTemperature makeFlashContext temperatureFromEnthalpy
  dsimp only
  have siEq : silicaDiagram q = silicaDiagram p := by
    simp [silicaDiagram,vaporReference,vaporCapacity,ironFusion,silicaFusion,sameMatter,sameCap]
  have feEq : ironDiagram q = ironDiagram p := by
    simp [ironDiagram,vaporReference,vaporCapacity,ironFusion,sameMatter,sameCap]
  have siF : silicaFusion q = silicaFusion p := by simp [silicaFusion,sameMatter]
  have feF : ironFusion q = ironFusion p := by simp [ironFusion,sameMatter]
  rw [sameMatter,siEq,feEq,siF,feF]
  by_cases noMin : p.matter.iron == 0 && p.matter.silica == 0
  · simp only [noMin,↓reduceIte,waterTempEq]
  · simp only [noMin,Bool.false_eq_true,↓reduceIte]
    by_cases h1 : h >= (silicaDiagram p).meltEnd
    · simp only [h1,↓reduceIte,waterTempEq]
    · by_cases h2 : h >= (silicaDiagram p).meltStart
      · simp only [h1,h2,↓reduceIte]
      · by_cases h3 : h >= (ironDiagram p).meltEnd
        · simp only [h1,h2,h3,↓reduceIte,waterTempEq]
        · by_cases h4 : h >= (ironDiagram p).meltStart
          · simp only [h1,h2,h3,h4,↓reduceIte]
          · simp only [h1,h2,h3,h4,↓reduceIte,waterTempEq]

private def flashEquilibriumFromContext (ctx : FlashContext) (p : Particle) (h : Int) : Nat :=
  let boilStart := ctx.fusion+ctx.liqCap*p.boilingFine/10000
  let boilEnd := max boilStart (ctx.vapRef+ctx.vapCap*p.boilingFine/10000)
  let vapor := ctxVapor ctx h p.boilingFine
  if ctx.dryGas == 0 then
    let reference := ctxReferenceVolume ctx h vapor
    let base := max p.mechanicalPressure (liquidReferencePressure reference)
    if reference+1000 >= cellVolume && h < (ctx.fusion+ctx.liqCap*saturationTemperatureFine base/10000 : Nat) then base
    else if vapor == 0 && h >= (boilStart : Int) && h < (boilEnd : Int) then p.phasePressure
    else
      let curPred := predictedFlashAtFine ctx h p.boilingFine
      if ((curPred : Int)-(p.phasePressure : Int)).natAbs <= 5000 then p.phasePressure
      else flashBracketSearch ctx h p.phasePressure curPred
  else
    if vapor == 0 && h >= (boilStart : Int) && h < (boilEnd : Int) then p.phasePressure
    else
      let curPred := predictedFlashAtFine ctx h p.boilingFine
      if ((curPred : Int)-(p.phasePressure : Int)).natAbs <= 5000 then p.phasePressure
      else flashBracketSearch ctx h p.phasePressure curPred

@[noinline] def flashEquilibriumPressure (p : Particle) (h : Int) : Nat :=
  flashEquilibriumFromContext (makeFlashContext p h) p h

/-- All executable fast paths and the full search obey the same vapor-pressure
    safety bound. The 5 Pa tolerance avoids repeatedly solving an already
    equilibrated cell. The high endpoint assumption states the curve's domain. -/
theorem flash_equilibrium_vapor_pressure_within_tolerance (p : Particle) (h : Int)
    (domain : predictedFlashPartialPressure p h maximumSaturationPressure <= maximumSaturationPressure) :
    predictedFlashPartialPressure p h (flashEquilibriumPressure p h) <= flashEquilibriumPressure p h+5000 := by
  unfold flashEquilibriumPressure flashEquilibriumFromContext
  dsimp only
  have curPredEq : predictedFlashAtFine (makeFlashContext p h) h p.boilingFine =
      predictedFlashPartialPressure p h p.phasePressure := by
    rw [p.boilingFine_eq]
    exact predicted_flash_at_fine_matches p h p.phasePressure
  have vapZeroEq : ctxVapor (makeFlashContext p h) h p.boilingFine = vaporWaterFromEnthalpy p h :=
    ctx_vapor_matches p h p rfl rfl
  split
  · split
    · rename_i cold
      simp only [Bool.and_eq_true,decide_eq_true_eq] at cold
      have boilEq : h < (waterDiagram (atPressure p _)).boilStart := cold.2
      have noVapor := no_vapor_below_boiling _ _ boilEq
      simp only [predictedFlashPartialPressure,noVapor,Nat.mul_zero,Nat.zero_div]
      omega
    · split
      · rename_i plateau
        simp only [Bool.and_eq_true,beq_iff_eq,decide_eq_true_eq] at plateau
        have noVap : vaporWaterFromEnthalpy p h = 0 := by rw [← vapZeroEq]; exact plateau.1.1
        simp only [predictedFlashPartialPressure,reapplying_current_phase_pressure_changes_nothing,
          noVap,Nat.mul_zero,Nat.zero_div]
        omega
      · split
        · rename_i withinTol
          rw [curPredEq] at withinTol
          omega
        · have safe := flash_bracket_search_safe p h p.phasePressure
            (predictedFlashAtFine (makeFlashContext p h) h p.boilingFine) (by rw [p.boilingFine_eq]) domain
          omega
  · split
    · rename_i plateau
      simp only [Bool.and_eq_true,beq_iff_eq,decide_eq_true_eq] at plateau
      have noVap : vaporWaterFromEnthalpy p h = 0 := by rw [← vapZeroEq]; exact plateau.1.1
      simp only [predictedFlashPartialPressure,reapplying_current_phase_pressure_changes_nothing,
        noVap,Nat.mul_zero,Nat.zero_div]
      omega
    · split
      · rename_i withinTol
        rw [curPredEq] at withinTol
        omega
      · have safe := flash_bracket_search_safe p h p.phasePressure
          (predictedFlashAtFine (makeFlashContext p h) h p.boilingFine) (by rw [p.boilingFine_eq]) domain
        omega

/-- Equilibrium changes phase fractions and pressure, never molecular inventory
    or total energy. Each actual cell edit carries these certificates. -/
def equilibriumParticleFromInternalEnergy (p : Particle) (h : Int) : Particle :=
  let target := if p.matter.water == 0 then p.phasePressure else flashEquilibriumPressure p h
  let q := if p.matter.water == 0 then p else atPressure p target
  let vapor := vaporWaterFromEnthalpy q h
  let gas := dryGasMoles q.matter+vapor
  let reference := referenceLiquidVolume (liquidMatterFromInternalEnergy q h)
  let pressure := if gas == 0 then quantizedLiquidPressure reference p.mechanicalPressure
    else mechanicalPressureFromInternalEnergy q h
  {q with mechanicalPressure := pressure}

def equilibriumParticleFast (p : Particle) (h : Int) : Particle :=
  if p.matter.water == 0 then
    let gas := dryGasMoles p.matter
    if p.dryMass == 0 then
      let pressure := if gas == 0 then quantizedLiquidPressure 0 p.mechanicalPressure
        else (idealGasPressure gas (h/max 1 p.capacity)).toNat
      {p with mechanicalPressure := pressure}
    else
      let reference := referenceLiquidVolume (liquidMatterFromInternalEnergy p h)
      let pressure := if gas == 0 then quantizedLiquidPressure reference p.mechanicalPressure
        else mechanicalEOSPressure reference gas (temperatureFromEnthalpy p h)
      {p with mechanicalPressure := pressure}
  else
    let ctx := makeFlashContext p h
    let target := flashEquilibriumFromContext ctx p h
    let q := if target == p.phasePressure then p else atPressure p target
    let vapor := ctxVapor ctx h q.boilingFine
    let gas := ctx.dryGas+vapor
    let reference := ctxReferenceVolume ctx h vapor
    let pressure := if gas == 0 then quantizedLiquidPressure reference p.mechanicalPressure
      else mechanicalEOSPressure reference gas (ctxTemperature ctx q.boilingFine)
    {q with mechanicalPressure := pressure}

theorem equilibrium_particle_fast_matches_reference (p : Particle) (h : Int) :
    equilibriumParticleFast p h = equilibriumParticleFromInternalEnergy p h := by
  unfold equilibriumParticleFast equilibriumParticleFromInternalEnergy
  by_cases dry : p.matter.water = 0
  · have dryB : (p.matter.water == 0) = true := by simp [dry]
    simp only [dryB,↓reduceIte,vaporWaterFromEnthalpy,Nat.add_zero]
    by_cases pureGas : p.dryMass = 0
    · have pureB : (p.dryMass == 0) = true := by simp [pureGas]
      obtain ⟨_,_,_,_,_,_,_,_,iron,_,_,_,_,_⟩ := zero_dry_mass_has_no_condensed_species p pureGas
      have silica := (zero_dry_mass_has_no_condensed_species p pureGas).2.2.2.1
      have refZero : referenceLiquidVolume (liquidMatterFromInternalEnergy p h) = 0 := by
        simp [liquidMatterFromInternalEnergy,dryB,pureB,referenceLiquidVolume]
      have tempEq : temperatureFromEnthalpy p h = h/max 1 p.capacity := by
        simp [temperatureFromEnthalpy,iron,silica,waterTemperatureFromInternalEnergy,dry]
      simp [pureB,refZero,mechanicalPressureFromInternalEnergy,vaporWaterFromEnthalpy,dry,
        mechanicalEOSPressure,tempEq]
    · have pureB : (p.dryMass == 0) = false := by simp [pureGas]
      simp [pureB,mechanicalPressureFromInternalEnergy,vaporWaterFromEnthalpy,dry]
  · have dryB : (p.matter.water == 0) = false := by simp [dry]
    simp only [dryB,Bool.false_eq_true,↓reduceIte]
    change (let ctx := makeFlashContext p h
      let target := flashEquilibriumPressure p h
      let q := if target == p.phasePressure then p else atPressure p target
      let vapor := ctxVapor ctx h q.boilingFine
      let gas := ctx.dryGas+vapor
      let reference := ctxReferenceVolume ctx h vapor
      let pressure := if gas == 0 then quantizedLiquidPressure reference p.mechanicalPressure
        else mechanicalEOSPressure reference gas (ctxTemperature ctx q.boilingFine)
      {q with mechanicalPressure := pressure}) = _
    dsimp only
    let target := flashEquilibriumPressure p h
    have qEq : (if target == p.phasePressure then p else atPressure p target) = atPressure p target := by
      by_cases same : target = p.phasePressure
      · simp [same,reapplying_current_phase_pressure_changes_nothing]
      · simp [same]
    rw [qEq]
    have vEq : ctxVapor (makeFlashContext p h) h (atPressure p target).boilingFine =
        vaporWaterFromEnthalpy (atPressure p target) h :=
      ctx_vapor_matches p h (atPressure p target) rfl rfl
    have rEq : ctxReferenceVolume (makeFlashContext p h) h (vaporWaterFromEnthalpy (atPressure p target) h) =
        referenceLiquidVolume (liquidMatterFromInternalEnergy (atPressure p target) h) :=
      ctx_reference_volume_matches p h (atPressure p target) rfl rfl
    have tEq : ctxTemperature (makeFlashContext p h) (atPressure p target).boilingFine =
        temperatureFromEnthalpy (atPressure p target) h :=
      ctx_temperature_matches p h (atPressure p target) rfl rfl
    have gEq : (makeFlashContext p h).dryGas = dryGasMoles (atPressure p target).matter := rfl
    rw [vEq,rEq,tEq,gEq]
    simp [mechanicalPressureFromInternalEnergy,target]

@[csimp] theorem compile_equilibrium_particle_fast :
    equilibriumParticleFromInternalEnergy = equilibriumParticleFast := by
  funext p h
  exact (equilibrium_particle_fast_matches_reference p h).symm

theorem flash_equilibrium_preserves_every_molecule (p : Particle) (h : Int) :
    (equilibriumParticleFromInternalEnergy p h).matter = p.matter := by
  dsimp only [equilibriumParticleFromInternalEnergy]
  split <;> rfl

theorem flash_equilibrium_preserves_total_energy (p : Particle) (h : Int) :
    (equilibriumParticleFromInternalEnergy p h).energy = p.energy := by
  dsimp only [equilibriumParticleFromInternalEnergy]
  split <;> rfl


end Sand2
