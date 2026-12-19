# VX-50 valve actuator

The VX-50 turns a ball valve with a small electric motor. This synthetic
manual describes its stroke, its wiring, and its calibration, and it applies
to every actuator with a serial number above 4000.

## Technical data

The actuator needs a supply of 24 V and moves the valve from fully open to
fully closed in a stroke of 12 s. The motor stops by itself when it reaches an
end stop, so the valve never forces its seat. The torque is limited to 50 Nm,
and the housing is sealed against splashing water.

Connect the supply to the two upper terminals and the control signal to the
two lower terminals. Never connect the supply to the signal terminals.

## Calibration

Calibrate the end stops after you mount the actuator or replace the valve.
Close the valve first. Then hold the CAL button for 5 s until the status lamp
blinks twice. The actuator now opens the valve once, stores both end stops,
and closes it again. The whole run takes about 30 s.

If the status lamp blinks quickly, the motor met no end stop within 30 s.
Check the coupling between the actuator and the valve stem, and repeat the
calibration with the valve closed. Do not open the housing during the run.
