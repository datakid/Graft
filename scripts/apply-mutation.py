import json
import sys

wanted = sys.argv[1]
with open("scripts/live-mutations.json", encoding="utf-8") as handle:
    table = json.load(handle)
for row in table:
    if row["id"] != wanted:
        continue
    if len(sys.argv) > 2 and sys.argv[2] == "--expect":
        print(row["expect"])
        sys.exit(0)
    with open(row["file"], encoding="utf-8", newline="") as handle:
        text = handle.read()
    old = row["old"]
    if "\r\n" in text and "\r\n" not in old:
        old = old.replace("\n", "\r\n")
        new = row["new"].replace("\n", "\r\n")
    else:
        new = row["new"]
    count = text.count(old)
    if count != 1:
        print(f"{wanted}: the old text occurs {count} times in {row['file']}")
        sys.exit(3)
    with open(row["file"], "w", encoding="utf-8", newline="") as handle:
        handle.write(text.replace(old, new))
    print(f"{wanted}: applied to {row['file']}")
    sys.exit(0)
print(f"{wanted}: no such mutation")
sys.exit(3)
