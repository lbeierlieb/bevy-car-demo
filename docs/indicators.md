# Indicators and hazard lights (traffic)

Being built; deleted once done (what's worth knowing moves to the notes).

1. `looks::Lamps` gets the indicators (left, right; both = hazards), two more bits on the
   wire; `PROTOCOL` bumped, wire bytes re-recorded. Players' cars send none.
2. Lenses: the outer quarter (seen from the front / behind) of each head and tail lamp is
   the indicator (`body::model`), lit amber by `night` while blinking on (per car phase,
   local), else as the lamp it was cut from.
3. Traffic signals a turn of more than 30° at a junction with a choice (and a dead
   end's U-turn, left) from 3 s (at least 30 m) before the corner until through it.
4. A wreck blinks its hazards until it despawns.
5. Notes: visuals skill (lamps), physics "Traffic", backlog.
