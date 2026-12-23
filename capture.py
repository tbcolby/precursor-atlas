"""Renode capture sequence for Atlas (not yet run).

Run from xous-dev-toolkit:
    python3 scripts/renode_capture.py --app atlas --script ../precursor-atlas/capture.py

Contract: run(ctl, outdir) -> number of failed steps. The app is already launched.
"""
import os


def run(ctl, outdir) -> int:
    failures = 0

    def shot(name):
        nonlocal failures
        if not ctl.try_screenshot(os.path.join(outdir, name)):
            failures += 1

    shot("01_first.png")
    ctl.inject_line("")              # close the greeting
    ctl.sleep(2.0)
    ctl.timed_key("Right", after=2.0)
    shot("02_town.png")
    ctl.inject_string("lib")         # find
    ctl.sleep(2.0)
    shot("03_find.png")
    ctl.inject_line("")              # go there
    ctl.sleep(2.0)
    shot("04_card.png")
    ctl.inject_line("")              # the way there
    ctl.sleep(1.0)
    ctl.timed_key("Down", after=1.0)  # start: find a name
    ctl.inject_line("")
    ctl.sleep(1.0)
    ctl.inject_string("tansy quay station")
    ctl.sleep(2.0)
    ctl.inject_line("")
    ctl.sleep(4.0)
    shot("05_way.png")
    ctl.inject_line("")              # walk
    ctl.sleep(2.0)
    ctl.inject_line("")
    ctl.sleep(2.0)
    shot("06_walk.png")
    ctl.timed_key("F4", after=2.0)
    shot("07_left.png")
    return failures
