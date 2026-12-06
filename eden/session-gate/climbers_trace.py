"""Compare native leader and partner observations from one Training visit."""
from collections import defaultdict
import math
import re


HISTORY_FRAMES = 16
ATTACK = 1
JAB = 39


PAIR = re.compile(
    r"\[TrainingRooms\] partner_probe frame=(\d+) owner=(\d+) entry=([01]) phase=([a-z0-9-]+)"
    r" leader=(\S+) partner=(\S+)$"
)


REACTION = re.compile(
    r"\[TrainingRooms\] partner_probe_reaction frame=(\d+) owner=(\d+) entry=([01]) id=([0-9a-f]{8})"
    r" stock=(\S+) applied=(\S+)$"
)

def decode_body(text):
    fields = text.split(",")
    if len(fields) != 8:
        raise RuntimeError("The native partner probe body must have eight fields")
    actor, buttons = (int(value, 16) for value in fields[:2])
    stick_x, stick_y = map(float, fields[2:4])
    status, situation = map(int, fields[4:6])
    x, y = map(float, fields[6:8])
    if (not actor or not -1.25 <= stick_x <= 1.25 or not -1.25 <= stick_y <= 1.25
            or not math.isfinite(x) or not math.isfinite(y)):
        raise RuntimeError("The native partner probe returned an out-of-range body")
    return {"id": actor, "buttons": buttons, "left_x": stick_x, "left_y": stick_y,
            "status": status, "situation": situation, "x": x, "y": y}


def parse_phase(lines, phase, entry):
    samples = []
    for line in lines:
        match = PAIR.search(line)
        if match is None or match[4] != phase or int(match[3]) != entry:
            continue
        partner_word = match[6]
        unknown = partner_word in ("absent", "unavailable")
        samples.append({"frame": int(match[1]), "owner": int(match[2]), "entry": entry, "phase": phase,
                        "leader": decode_body(match[5]), "partner": None if unknown else decode_body(partner_word),
                        "partner_link": partner_word if unknown else "present"})
    owners = {row["owner"] for row in samples}
    if len(owners) != 1 or 0 in owners:
        raise RuntimeError(f"Expected one owned native observation stream for {phase}")
    return samples


def input_edges(frames, actor, value):
    """An asserted edge must follow a known sample from the same native actor."""
    edges = defaultdict(list)
    previous = None
    for sample in frames:
        body = sample[actor]
        if body is None:
            previous = None
            continue
        current = (body["id"], value(body))
        if previous is not None and previous[0] == current[0] and current[1] and previous[1] != current[1]:
            edges[current[1]].append(sample["frame"])
        previous = current
    return dict(edges)


def pair_edges(leader, partner):
    """Consume each delayed partner edge once and pair only identical input directions."""
    scores = []
    for word, origins in leader.items():
        remaining = list(partner.get(word, []))
        for start in origins:
            candidates = [frame for frame in remaining if 0 < frame - start <= HISTORY_FRAMES]
            if candidates:
                observed = candidates[0]
                remaining.remove(observed)
                scores.append({"value": word, "leader": start, "partner": observed, "lag": observed - start})
    return sorted(scores, key=lambda score: score["leader"])


def sign_x(body):
    x = body["left_x"]
    return -1 if x <= -.25 else 1 if x >= .25 else 0


def attack(body):
    return int(bool(body["buttons"] & ATTACK))


def native_motion(frames, actor, status, start):
    """Input with no corroborating native animation is not an action witness."""
    return next((sample["frame"] for sample in frames if start <= sample["frame"] <= start + 10
                 and sample[actor] is not None and sample[actor]["status"] == status), None)


def same_partner(frames, event):
    identities = [row["partner"]["id"] if row["partner"] is not None else None
                  for row in frames if event["leader"] <= row["frame"] <= event["partner"]]
    return bool(identities) and identities[0] is not None and len(set(identities)) == 1


def measured_phase(frames):
    frames = sorted(frames, key=lambda sample: sample["frame"])
    if len({row["frame"] for row in frames}) != len(frames):
        raise RuntimeError("Expected one paired snapshot per native frame")
    present = [row for row in frames if row["partner"] is not None]
    if not present:
        raise RuntimeError("No direct paired native observation")
    attack_edges = {actor: input_edges(frames, actor, attack) for actor in ("leader", "partner")}
    sticks = {actor: input_edges(frames, actor, sign_x) for actor in ("leader", "partner")}
    jabs = [dict(edge, leader_action=native_motion(frames, "leader", JAB, edge["leader"]),
                 partner_action=native_motion(frames, "partner", JAB, edge["partner"]))
            for edge in pair_edges(attack_edges["leader"], attack_edges["partner"]) if same_partner(frames, edge)]
    stick_delays = [event for event in pair_edges(sticks["leader"], sticks["partner"]) if same_partner(frames, event)]
    separation = []
    for event in stick_delays:
        motion = [row for row in present if event["leader"] <= row["frame"] <= event["partner"]]
        if not motion:
            continue
        gaps = [abs(row["leader"]["x"] - row["partner"]["x"]) for row in motion]
        separation.append({"first": gaps[0], "smallest": min(gaps), "largest": max(gaps), "last": gaps[-1],
                           "start_frame": motion[0]["frame"], "peak_frame": motion[gaps.index(max(gaps))]["frame"]})
    first = present[0]["frame"]
    absent_after_pair = [row["frame"] for row in frames if row["frame"] > first and row.get("partner_link") == "absent"]
    return {"observed_frames": len(frames), "partner_frames": len(present), "attack_edges": attack_edges,
            "stick_edges": sticks, "jabs": jabs, "stick_delays": stick_delays, "separation": separation,
            "absence_after_pair": absent_after_pair}


def assert_fixed_phase(phase, control=None):
    jabs = [edge["lag"] for edge in phase["jabs"] if edge["leader_action"] is not None
            and edge["partner_action"] is not None]
    motion = [edge["lag"] for edge in phase["stick_delays"]]
    if len(jabs) != 3 or not motion:
        raise RuntimeError("The fixed segment needs three independently observed paired jabs and a delayed stick edge")
    if not any(event["largest"] - event["smallest"] >= .75 for event in phase["separation"]):
        raise RuntimeError("No independently sampled leader and partner movement before the delayed stick edge")
    if control is not None:
        for label, current, expected in (
            ("jab", jabs, [edge["lag"] for edge in control["jabs"]]),
            ("left stick", motion, [edge["lag"] for edge in control["stick_delays"]]),
        ):
            if any(delay < min(expected) - 1 or delay > max(expected) + 1 for delay in current):
                raise RuntimeError(f"Measured {label} delay differs from the observed human calibration")
    return {"attack_delays": jabs, "left_stick_delays": motion}


def reaction_events(lines, entry):
    def input_fields(text):
        buttons, x, y = text.split(",")
        return {"buttons": int(buttons, 16), "left_x": float(x), "left_y": float(y)}
    events = []
    for line in lines:
        match = REACTION.search(line)
        if match and int(match[3]) == entry:
            events.append({"frame": int(match[1]), "owner": int(match[2]), "actor": int(match[4], 16),
                           "stock": input_fields(match[5]), "applied": input_fields(match[6])})
    return events


def assert_aerial_drift(controller, inward, expected):
    if reaction_events(controller, 1):
        raise RuntimeError("Unticked Aerial Drift unexpectedly contributed an input")
    control = parse_phase(controller, "cpu-idle", 1)
    if not any(row["partner"] is not None and row["leader"]["status"] == 54 for row in control):
        raise RuntimeError("No paired native control Forward Air")
    frames = parse_phase(inward, "cpu-idle", 1)
    paired = measured_phase(frames)
    events = reaction_events(inward, 1)
    for event in events:
        stock, applied = event["stock"], event["applied"]
        if (sign_x(applied) != expected or sign_x(stock) == expected
                or stock["buttons"] != applied["buttons"] or stock["left_y"] != applied["left_y"]):
            continue
        leader = next((row for row in frames if event["frame"] <= row["frame"] <= event["frame"] + 1
                       and row["owner"] == event["owner"] and row["leader"]["id"] == event["actor"]
                       and sign_x(row["leader"]) == expected and row["leader"]["status"] == 54), None)
        if leader is None:
            continue
        for edge in paired["stick_delays"]:
            if edge["value"] == expected and abs(edge["leader"] - leader["frame"]) <= 1:
                return {"winning_write": event, "paired_stick_edge": edge,
                        "control_forward_air_frames": [row["frame"] for row in control if row["leader"]["status"] == 54]}
    raise RuntimeError("No receipt-owned inward reaction write followed by the same native partner direction")
