"""Behavioral check shared by the released reproduction and candidate stage row."""
def stage_retired(before, after):
    if before['stage'] == after['stage'] or not before['last_sample_count']:
        raise ValueError('Need a recorded take and a completed stage replacement')
    for key in ('boot', 'session_id', 'p1_kind', 'cpu_kind', 'record_serial'):
        if before[key] != after[key]:
            raise ValueError(f'{key} changed; stage replacement was not isolated')
    if before['trace_epoch'] == after['trace_epoch']:
        raise AssertionError(f"stage {before['stage']}→{after['stage']} kept trace epoch {after['trace_epoch']}")


if __name__ == '__main__':
    import json, sys
    with open(sys.argv[1]) as receipt:
        row = json.load(receipt)
    stage_retired(row['before'], row['after'])
