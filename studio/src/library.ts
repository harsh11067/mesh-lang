// The worlds that come with the Studio.
import room from "../../examples/room.mesh";
import radiator from "../../examples/radiator.mesh";
import thermostat from "../../examples/thermostat.mesh";
import insulation from "../../examples/insulation.mesh";
import heatsink from "../../examples/heatsink.mesh";
import roof from "../../examples/roof.mesh";
import coffee from "../../examples/coffee.mesh";
import vortices from "../../examples/vortices.mesh";
import lamp from "../../examples/lamp.mesh";
import tsunami from "../../examples/tsunami.mesh";
import ripples from "../../examples/ripples.mesh";
import slit from "../../examples/slit.mesh";
import river from "../../examples/river.mesh";
import outbreak from "../../examples/outbreak.mesh";
import wildfire from "../../examples/wildfire.mesh";
import pipe from "../../examples/pipe.mesh";
import lens from "../../examples/lens.mesh";
import spots from "../../examples/spots.mesh";

export const LIBRARY: { group: string; worlds: [string, string, string][] }[] = [
  { group: "Heat", worlds: [["room", "Room", room], ["radiator", "Radiator in 3D", radiator], ["thermostat", "Thermostat", thermostat], ["roof", "Hot roof in Hyderabad", roof], ["insulation", "Wall insulation", insulation], ["pipe", "Frozen pipe", pipe], ["heatsink", "Heat sink", heatsink], ["coffee", "Cooling coffee", coffee]] },
  { group: "Air and water", worlds: [["vortices", "Vortex street", vortices], ["lamp", "Lava lamp", lamp], ["tsunami", "Tsunami", tsunami], ["ripples", "Ripples", ripples], ["river", "River pollution", river]] },
  { group: "Life and light", worlds: [["outbreak", "Outbreak", outbreak], ["wildfire", "Wildfire", wildfire], ["spots", "Leopard spots", spots], ["slit", "Two slits", slit], ["lens", "Light in a lens", lens]] },
];
/** The opening comment of a program, as a description. */
export const about = (text: string) => (text.match(/^(#.*\n)+/)?.[0] ?? "").replace(/^# ?/gm, "").replace(/\s+/g, " ").trim();
