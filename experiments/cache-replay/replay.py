"""Replay logical page reads. No OS cache configuration is changed."""
import io
import subprocess
import zipfile
from collections import OrderedDict

PAGE = 4096
REVISION = "e3f5a681fb040d5adbcba0977a8d9eb7f689c6f7"


class RecordedReads(io.BytesIO):
    def __init__(self, data):
        super().__init__(data)
        self.events = []

    def read(self, size=-1):
        start = self.tell()
        data = super().read(size)
        if data:
            for page in range(start // PAGE, (start + len(data) - 1) // PAGE + 1):
                self.events.append(("archive", page, False))
        return data


def archive_reads():
    data = subprocess.check_output(["git", "archive", "--format=zip", REVISION])
    reader = RecordedReads(data)
    with zipfile.ZipFile(reader) as archive:
        if archive.testzip() is not None:
            raise ValueError("archive checksum failed")
    return reader.events


def replay(events, policy, slots=4):
    caches = {}
    misses = {}
    for client, page, once in events:
        cache = caches.setdefault(client, OrderedDict())
        misses.setdefault(client, 0)
        if page in cache:
            cache.move_to_end(page)
            continue
        misses[client] += 1
        if policy == "explicit" and once:
            continue
        if len(cache) == slots:
            cache.popitem(last=False)
        cache[page] = None
        if policy == "hint" and once:
            cache.move_to_end(page, last=False)
    return misses


def mixed(stale=False):
    events = []
    for step in range(32):
        events.extend(("app", page, stale) for page in range(4))
        events.append(("app", step + 4, not stale))
        events.append(("reader", step % 3, False))
    return events


if __name__ == "__main__":
    workloads = {
        "scan+index": mixed(), "reversed hints": mixed(stale=True),
        "fits LRU": [("app", step % 4, False) for step in range(96)],
        "ZIP verification": archive_reads(),
    }
    for name, events in workloads.items():
        for policy in ("LRU", "hint", "explicit"):
            print(name, policy, replay(events, policy))
    for name in ("scan+index", "reversed hints"):
        for slots in range(2, 7):
            misses = [replay(workloads[name], p, slots)["app"]
                      for p in ("LRU", "hint", "explicit")]
            print(name, slots, "slots", misses)
