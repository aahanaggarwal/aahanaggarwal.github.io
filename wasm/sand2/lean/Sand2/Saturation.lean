import Std

namespace Sand2

/-- The type requires every pressure and temperature knot to increase. Bad
    interpolation data cannot construct a curve without a false proof. -/
inductive SaturationCurve : Nat → Nat → Type where
  | stop {p₀ t₀ : Nat} : SaturationCurve p₀ t₀
  | next {p₀ t₀ : Nat} (p₁ t₁ : Nat) (pressure : p₀ < p₁) (temperature : t₀ < t₁)
      (tail : SaturationCurve p₁ t₁) : SaturationCurve p₀ t₀

def interpolateSaturation (p₀ t₀ p₁ t₁ p : Nat) : Nat :=
  t₀+min (t₁-t₀) ((p-p₀)*(t₁-t₀)/max 1 (p₁-p₀))

@[noinline] def curveTemperature (curve : SaturationCurve p₀ t₀) (p : Nat) : Nat :=
  if p <= p₀ then t₀ else
    match curve with
    | .stop => t₀
    | .next p₁ t₁ _ _ tail =>
      if p < p₁ then interpolateSaturation p₀ t₀ p₁ t₁ p else curveTemperature tail p

def lastTemperature : SaturationCurve p₀ t₀ → Nat
  | .stop => t₀
  | .next _ _ _ _ tail => lastTemperature tail

theorem interpolation_within_endpoints (p₀ t₀ p₁ t₁ p : Nat) (ordered : t₀ <= t₁) :
    t₀ <= interpolateSaturation p₀ t₀ p₁ t₁ p ∧ interpolateSaturation p₀ t₀ p₁ t₁ p <= t₁ := by
  constructor
  · exact Nat.le_add_right _ _
  · have bound := Nat.min_le_left (t₁-t₀) ((p-p₀)*(t₁-t₀)/max 1 (p₁-p₀))
    calc
      interpolateSaturation p₀ t₀ p₁ t₁ p <= t₀+(t₁-t₀) := Nat.add_le_add_left bound _
      _ = t₁ := by omega

theorem interpolation_monotone (p₀ t₀ p₁ t₁ p q : Nat) (ordered : p <= q) :
    interpolateSaturation p₀ t₀ p₁ t₁ p <= interpolateSaturation p₀ t₀ p₁ t₁ q := by
  have sub := Nat.sub_le_sub_right ordered p₀
  have mul := Nat.mul_le_mul_right (t₁-t₀) sub
  have divide := Nat.div_le_div_right (c := max 1 (p₁-p₀)) mul
  unfold interpolateSaturation
  omega

theorem curve_temperature_lower_bound (curve : SaturationCurve p₀ t₀) (p : Nat) :
    t₀ <= curveTemperature curve p := by
  induction curve generalizing p with
  | stop => simp [curveTemperature]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    by_cases lo : p <= p₀
    · simp [curveTemperature,lo]
    · by_cases hi : p < p₁
      · simpa only [curveTemperature,lo,hi,↓reduceIte] using (interpolation_within_endpoints p₀ t₀ p₁ t₁ p (by omega)).1
      · simpa only [curveTemperature,lo,hi,↓reduceIte] using Nat.le_trans (Nat.le_of_lt ht) (ih p)

theorem curve_temperature_upper_bound (curve : SaturationCurve p₀ t₀) (p : Nat) :
    curveTemperature curve p <= lastTemperature curve := by
  induction curve generalizing p with
  | stop => simp [curveTemperature,lastTemperature]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    have lastBound := Nat.le_trans (curve_temperature_lower_bound tail p) (ih p)
    by_cases lo : p <= p₀
    · simp only [curveTemperature,lastTemperature,lo,↓reduceIte]
      exact Nat.le_trans (Nat.le_of_lt ht) lastBound
    · by_cases hi : p < p₁
      · simp only [curveTemperature,lastTemperature,lo,hi,↓reduceIte]
        exact Nat.le_trans (interpolation_within_endpoints p₀ t₀ p₁ t₁ p (Nat.le_of_lt ht)).2 lastBound
      · simpa only [curveTemperature,lastTemperature,lo,hi,↓reduceIte] using ih p

theorem curve_temperature_monotone (curve : SaturationCurve p₀ t₀) (p q : Nat) (ordered : p <= q) :
    curveTemperature curve p <= curveTemperature curve q := by
  induction curve generalizing p q with
  | stop => simp [curveTemperature]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    by_cases plo : p <= p₀
    · simpa only [curveTemperature,plo,↓reduceIte] using curve_temperature_lower_bound (.next p₁ t₁ hp ht tail) q
    · have qlo : ¬q <= p₀ := by omega
      simp only [curveTemperature,plo,qlo,↓reduceIte]
      by_cases pi : p < p₁
      · by_cases qi : q < p₁
        · simp only [pi,qi,↓reduceIte]
          exact interpolation_monotone _ _ _ _ _ _ ordered
        · simp only [pi,qi,↓reduceIte]
          exact Nat.le_trans (interpolation_within_endpoints p₀ t₀ p₁ t₁ p (by omega)).2 (curve_temperature_lower_bound tail q)
      · have qi : ¬q < p₁ := by omega
        simp only [pi,qi,↓reduceIte]
        exact ih p q ordered

/-- The same certified knots evaluated at one-millionth of a Celsius degree.
    Fine equilibrium avoids a one-centidegree jump manufacturing large amounts
    of vapor in a nearly full liquid cell. -/
@[noinline] def curveTemperatureFine (curve : SaturationCurve p₀ t₀) (p : Nat) : Nat :=
  if p <= p₀ then t₀*10000 else
    match curve with
    | .stop => t₀*10000
    | .next p₁ t₁ _ _ tail =>
      if p < p₁ then interpolateSaturation p₀ (t₀*10000) p₁ (t₁*10000) p
      else curveTemperatureFine tail p

theorem fine_curve_temperature_lower_bound (curve : SaturationCurve p₀ t₀) (p : Nat) :
    t₀*10000 <= curveTemperatureFine curve p := by
  induction curve generalizing p with
  | stop => simp [curveTemperatureFine]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    by_cases lo : p <= p₀
    · simp [curveTemperatureFine,lo]
    · by_cases hi : p < p₁
      · simpa only [curveTemperatureFine,lo,hi,↓reduceIte] using
          (interpolation_within_endpoints p₀ (t₀*10000) p₁ (t₁*10000) p (by omega)).1
      · simpa only [curveTemperatureFine,lo,hi,↓reduceIte] using
          Nat.le_trans (show t₀*10000 <= t₁*10000 by omega) (ih p)

theorem fine_curve_temperature_upper_bound (curve : SaturationCurve p₀ t₀) (p : Nat) :
    curveTemperatureFine curve p <= lastTemperature curve*10000 := by
  induction curve generalizing p with
  | stop => simp [curveTemperatureFine,lastTemperature]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    have lastBound := Nat.le_trans (fine_curve_temperature_lower_bound tail p) (ih p)
    by_cases lo : p <= p₀
    · simp only [curveTemperatureFine,lastTemperature,lo,↓reduceIte]
      exact Nat.le_trans (Nat.mul_le_mul_right 10000 (Nat.le_of_lt ht)) lastBound
    · by_cases hi : p < p₁
      · simp only [curveTemperatureFine,lastTemperature,lo,hi,↓reduceIte]
        exact Nat.le_trans (interpolation_within_endpoints p₀ (t₀*10000) p₁ (t₁*10000) p (Nat.mul_le_mul_right 10000 (Nat.le_of_lt ht))).2 lastBound
      · simpa only [curveTemperatureFine,lastTemperature,lo,hi,↓reduceIte] using ih p

theorem fine_curve_temperature_monotone (curve : SaturationCurve p₀ t₀) (p q : Nat) (ordered : p <= q) :
    curveTemperatureFine curve p <= curveTemperatureFine curve q := by
  induction curve generalizing p q with
  | stop => simp [curveTemperatureFine]
  | @next p₀ t₀ p₁ t₁ hp ht tail ih =>
    by_cases plo : p <= p₀
    · simpa only [curveTemperatureFine,plo,↓reduceIte] using fine_curve_temperature_lower_bound (.next p₁ t₁ hp ht tail) q
    · have qlo : ¬q <= p₀ := by omega
      simp only [curveTemperatureFine,plo,qlo,↓reduceIte]
      by_cases pi : p < p₁
      · by_cases qi : q < p₁
        · simp only [pi,qi,↓reduceIte]
          exact interpolation_monotone _ _ _ _ _ _ ordered
        · simp only [pi,qi,↓reduceIte]
          exact Nat.le_trans (interpolation_within_endpoints p₀ (t₀*10000) p₁ (t₁*10000) p
            (Nat.mul_le_mul_right 10000 (Nat.le_of_lt ht))).2 (fine_curve_temperature_lower_bound tail q)
      · have qi : ¬q < p₁ := by omega
        simp only [pi,qi,↓reduceIte]
        exact ih p q ordered

/-- Rounded millipascal knots computed from the IAPWS SR1-86(1992) vapor-pressure
    equation, every 5 C from 0 to 200 C. The integer interpolation is the declared
    simulation approximation; it is not a verified real-arithmetic IAPWS solver.
    Source: https://iapws.org/technical-guidance/release/Supp-sat -/
def waterSaturation : SaturationCurve 611213 0 :=
  .next 872530 500 (by decide) (by decide) (
  .next 1228112 1000 (by decide) (by decide) (
  .next 1705677 1500 (by decide) (by decide) (
  .next 2339194 2000 (by decide) (by decide) (
  .next 3169824 2500 (by decide) (by decide) (
  .next 4246920 3000 (by decide) (by decide) (
  .next 5629057 3500 (by decide) (by decide) (
  .next 7385110 4000 (by decide) (by decide) (
  .next 9595338 4500 (by decide) (by decide) (
  .next 12352479 5000 (by decide) (by decide) (
  .next 15762843 5500 (by decide) (by decide) (
  .next 19947383 6000 (by decide) (by decide) (
  .next 25042730 6500 (by decide) (by decide) (
  .next 31202199 7000 (by decide) (by decide) (
  .next 38596731 7500 (by decide) (by decide) (
  .next 47415784 8000 (by decide) (by decide) (
  .next 57868145 8500 (by decide) (by decide) (
  .next 70182678 9000 (by decide) (by decide) (
  .next 84608985 9500 (by decide) (by decide) (
  .next 101417994 10000 (by decide) (by decide) (
  .next 120902451 10500 (by decide) (by decide) (
  .next 143377338 11000 (by decide) (by decide) (
  .next 169180207 11500 (by decide) (by decide) (
  .next 198671425 12000 (by decide) (by decide) (
  .next 232234353 12500 (by decide) (by decide) (
  .next 270275442 13000 (by decide) (by decide) (
  .next 313224269 13500 (by decide) (by decide) (
  .next 361533500 14000 (by decide) (by decide) (
  .next 415678806 14500 (by decide) (by decide) (
  .next 476158724 15000 (by decide) (by decide) (
  .next 543494473 15500 (by decide) (by decide) (
  .next 618229736 16000 (by decide) (by decide) (
  .next 700930415 16500 (by decide) (by decide) (
  .next 792184358 17000 (by decide) (by decide) (
  .next 892601074 17500 (by decide) (by decide) (
  .next 1002811446 18000 (by decide) (by decide) (
  .next 1123467439 18500 (by decide) (by decide) (
  .next 1255241817 19000 (by decide) (by decide) (
  .next 1398827879 19500 (by decide) (by decide) (
  .next 1554939222 20000 (by decide) (by decide) (
  .stop))))))))))))))))))))))))))))))))))))))))

def lastPressure : SaturationCurve p₀ t₀ → Nat
  | .stop => p₀
  | .next _ _ _ _ tail => lastPressure tail

def maximumSaturationPressure : Nat := lastPressure waterSaturation

@[noinline] def saturationTemperature (pressure : Nat) : Nat := curveTemperature waterSaturation pressure

theorem saturation_temperature_bounded (p : Nat) : saturationTemperature p <= 20000 := by
  exact curve_temperature_upper_bound waterSaturation p

theorem higher_pressure_cannot_lower_boiling_point (p q : Nat) (ordered : p <= q) :
    saturationTemperature p <= saturationTemperature q := curve_temperature_monotone waterSaturation p q ordered

@[noinline] def saturationTemperatureFine (pressure : Nat) : Nat := curveTemperatureFine waterSaturation pressure

theorem fine_saturation_temperature_bounded (p : Nat) : saturationTemperatureFine p <= 200000000 :=
  fine_curve_temperature_upper_bound waterSaturation p

theorem higher_pressure_cannot_lower_fine_boiling_point (p q : Nat) (ordered : p <= q) :
    saturationTemperatureFine p <= saturationTemperatureFine q :=
  fine_curve_temperature_monotone waterSaturation p q ordered

/-- Balanced binary search over the certified water saturation knots.
    Depth is at most 6 comparisons with no linked-list traversal. -/
private def waterSatSearch (scale p : Nat) : Nat :=
  if p < 101417994 then
    if p < 12352479 then
      if p < 3169824 then
        if p < 1228112 then
          if p <= 611213 then 0*scale
          else if p < 872530 then interpolateSaturation 611213 (0*scale) 872530 (500*scale) p
          else interpolateSaturation 872530 (500*scale) 1228112 (1000*scale) p
        else if p < 1705677 then interpolateSaturation 1228112 (1000*scale) 1705677 (1500*scale) p
        else if p < 2339194 then interpolateSaturation 1705677 (1500*scale) 2339194 (2000*scale) p
        else interpolateSaturation 2339194 (2000*scale) 3169824 (2500*scale) p
      else
        if p < 5629057 then
          if p < 4246920 then interpolateSaturation 3169824 (2500*scale) 4246920 (3000*scale) p
          else interpolateSaturation 4246920 (3000*scale) 5629057 (3500*scale) p
        else if p < 7385110 then interpolateSaturation 5629057 (3500*scale) 7385110 (4000*scale) p
        else if p < 9595338 then interpolateSaturation 7385110 (4000*scale) 9595338 (4500*scale) p
        else interpolateSaturation 9595338 (4500*scale) 12352479 (5000*scale) p
    else
      if p < 38596731 then
        if p < 19947383 then
          if p < 15762843 then interpolateSaturation 12352479 (5000*scale) 15762843 (5500*scale) p
          else interpolateSaturation 15762843 (5500*scale) 19947383 (6000*scale) p
        else if p < 25042730 then interpolateSaturation 19947383 (6000*scale) 25042730 (6500*scale) p
        else if p < 31202199 then interpolateSaturation 25042730 (6500*scale) 31202199 (7000*scale) p
        else interpolateSaturation 31202199 (7000*scale) 38596731 (7500*scale) p
      else
        if p < 57868145 then
          if p < 47415784 then interpolateSaturation 38596731 (7500*scale) 47415784 (8000*scale) p
          else interpolateSaturation 47415784 (8000*scale) 57868145 (8500*scale) p
        else if p < 70182678 then interpolateSaturation 57868145 (8500*scale) 70182678 (9000*scale) p
        else if p < 84608985 then interpolateSaturation 70182678 (9000*scale) 84608985 (9500*scale) p
        else interpolateSaturation 84608985 (9500*scale) 101417994 (10000*scale) p
  else
    if p < 476158724 then
      if p < 232234353 then
        if p < 143377338 then
          if p < 120902451 then interpolateSaturation 101417994 (10000*scale) 120902451 (10500*scale) p
          else interpolateSaturation 120902451 (10500*scale) 143377338 (11000*scale) p
        else if p < 169180207 then interpolateSaturation 143377338 (11000*scale) 169180207 (11500*scale) p
        else if p < 198671425 then interpolateSaturation 169180207 (11500*scale) 198671425 (12000*scale) p
        else interpolateSaturation 198671425 (12000*scale) 232234353 (12500*scale) p
      else
        if p < 313224269 then
          if p < 270275442 then interpolateSaturation 232234353 (12500*scale) 270275442 (13000*scale) p
          else interpolateSaturation 270275442 (13000*scale) 313224269 (13500*scale) p
        else if p < 361533500 then interpolateSaturation 313224269 (13500*scale) 361533500 (14000*scale) p
        else if p < 415678806 then interpolateSaturation 361533500 (14000*scale) 415678806 (14500*scale) p
        else interpolateSaturation 415678806 (14500*scale) 476158724 (15000*scale) p
    else
      if p < 892601074 then
        if p < 618229736 then
          if p < 543494473 then interpolateSaturation 476158724 (15000*scale) 543494473 (15500*scale) p
          else interpolateSaturation 543494473 (15500*scale) 618229736 (16000*scale) p
        else if p < 700930415 then interpolateSaturation 618229736 (16000*scale) 700930415 (16500*scale) p
        else if p < 792184358 then interpolateSaturation 700930415 (16500*scale) 792184358 (17000*scale) p
        else interpolateSaturation 792184358 (17000*scale) 892601074 (17500*scale) p
      else
        if p < 1123467439 then
          if p < 1002811446 then interpolateSaturation 892601074 (17500*scale) 1002811446 (18000*scale) p
          else interpolateSaturation 1002811446 (18000*scale) 1123467439 (18500*scale) p
        else if p < 1255241817 then interpolateSaturation 1123467439 (18500*scale) 1255241817 (19000*scale) p
        else if p < 1398827879 then interpolateSaturation 1255241817 (19000*scale) 1398827879 (19500*scale) p
        else if p < 1554939222 then interpolateSaturation 1398827879 (19500*scale) 1554939222 (20000*scale) p
        else 20000*scale

private def curveScaled (scale : Nat) : SaturationCurve p₀ t₀ → Nat → Nat
  | .stop, _ => t₀*scale
  | .next p₁ t₁ _ _ tail, p =>
    if p <= p₀ then t₀*scale
    else if p < p₁ then interpolateSaturation p₀ (t₀*scale) p₁ (t₁*scale) p
    else curveScaled scale tail p

private theorem curveScaled_one (curve : SaturationCurve p₀ t₀) (p : Nat) :
    curveScaled 1 curve p = curveTemperature curve p := by
  induction curve with
  | stop => simp [curveScaled,curveTemperature]
  | next p₁ t₁ hp ht tail ih =>
    simp only [curveScaled,curveTemperature,Nat.mul_one]
    split
    · rfl
    · split
      · rfl
      · exact ih

private theorem curveScaled_fine (curve : SaturationCurve p₀ t₀) (p : Nat) :
    curveScaled 10000 curve p = curveTemperatureFine curve p := by
  induction curve with
  | stop => simp [curveScaled,curveTemperatureFine]
  | next p₁ t₁ hp ht tail ih =>
    simp only [curveScaled,curveTemperatureFine]
    split
    · rfl
    · split
      · rfl
      · exact ih

private theorem curveScaled_skip {p₀ t₀ p₁ t₁ : Nat} {hp : p₀ < p₁} {ht : t₀ < t₁}
    {tail : SaturationCurve p₁ t₁} {scale p : Nat} (ge : p₁ ≤ p) :
    curveScaled scale (.next p₁ t₁ hp ht tail) p = curveScaled scale tail p := by
  have h0 : ¬p ≤ p₀ := by omega
  have h1 : ¬p < p₁ := by omega
  simp [curveScaled,h0,h1]

private theorem curveScaled_hit {p₀ t₀ p₁ t₁ : Nat} {hp : p₀ < p₁} {ht : t₀ < t₁}
    {tail : SaturationCurve p₁ t₁} {scale p : Nat} (lo : p₀ ≤ p) (hi : p < p₁) :
    curveScaled scale (.next p₁ t₁ hp ht tail) p = interpolateSaturation p₀ (t₀*scale) p₁ (t₁*scale) p := by
  by_cases eq : p ≤ p₀
  · have same : p = p₀ := by omega
    subst same
    simp [curveScaled,interpolateSaturation]
  · simp [curveScaled,eq,hi]

private theorem curveScaled_low {p₀ t₀ p₁ t₁ : Nat} {hp : p₀ < p₁} {ht : t₀ < t₁}
    {tail : SaturationCurve p₁ t₁} {scale p : Nat} (le : p ≤ p₀) :
    curveScaled scale (.next p₁ t₁ hp ht tail) p = t₀*scale := by
  simp [curveScaled,le]

def saturationTemperatureFast (pressure : Nat) : Nat := waterSatSearch 1 pressure
def saturationTemperatureFineFast (pressure : Nat) : Nat := waterSatSearch 10000 pressure

set_option maxHeartbeats 2000000 in
private theorem waterSatSearch_eq (scale p : Nat) :
    waterSatSearch scale p = curveScaled scale waterSaturation p := by
  unfold waterSatSearch waterSaturation
  split
  · split
    · split
      · split
        · split
          · exact (curveScaled_low (by omega)).symm
          · split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
      · repeat rw [curveScaled_skip (by omega)]
        split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
    · repeat rw [curveScaled_skip (by omega)]
      split
      · split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
      · repeat rw [curveScaled_skip (by omega)]
        split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
  · repeat rw [curveScaled_skip (by omega)]
    split
    · split
      · split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
      · repeat rw [curveScaled_skip (by omega)]
        split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
    · repeat rw [curveScaled_skip (by omega)]
      split
      · split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
      · repeat rw [curveScaled_skip (by omega)]
        split
        · split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]; exact (curveScaled_hit (by omega) (by omega)).symm
        · repeat rw [curveScaled_skip (by omega)]
          split
          · exact (curveScaled_hit (by omega) (by omega)).symm
          · rw [curveScaled_skip (by omega)]
            split
            · exact (curveScaled_hit (by omega) (by omega)).symm
            · rw [curveScaled_skip (by omega)]
              split
              · exact (curveScaled_hit (by omega) (by omega)).symm
              · rw [curveScaled_skip (by omega)]; rfl

theorem saturation_binary_search_matches_curve (p : Nat) :
    saturationTemperatureFast p = saturationTemperature p :=
  (waterSatSearch_eq 1 p).trans (curveScaled_one waterSaturation p)

theorem fine_saturation_binary_search_matches_curve (p : Nat) :
    saturationTemperatureFineFast p = saturationTemperatureFine p :=
  (waterSatSearch_eq 10000 p).trans (curveScaled_fine waterSaturation p)

@[csimp] theorem compile_saturation_binary_search : saturationTemperature = saturationTemperatureFast := by
  funext p
  exact (saturation_binary_search_matches_curve p).symm

@[csimp] theorem compile_fine_saturation_binary_search : saturationTemperatureFine = saturationTemperatureFineFast := by
  funext p
  exact (fine_saturation_binary_search_matches_curve p).symm

end Sand2
