"""Compare a stationary sample captured on the pad with the actual held P1 root."""
def recorded_position(recorded, reviewed):
    if recorded['kind'] != reviewed['kind']:
        raise ValueError('Fighter changed while comparing a recording with its review')
    a, b = [[float(body[k]) for k in ('x', 'y')] for body in (recorded, reviewed)]
    if not all(abs(x-y) <= .05 for x, y in zip(a, b)):
        raise AssertionError(f'Recorded root {a}; Review held {b}')
