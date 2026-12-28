"""Portable build assets for the Player and loading screens."""
from pathlib import Path
import os
from tempfile import NamedTemporaryFile

ROOT = Path(__file__).resolve().parents[1] / "portable"
FILES = ("reshade-shaders/Textures/VM-Title.png", "reshade-shaders/Shaders/VM-Title.fx")
LEGACY = {"VM-" + name + ".png" for name in
          ("Boat", "Garage", "Hangar", "Hunter", "Motel", "Pool", "Rail",
           "Salvage", "Store", "Truck", "Trunk")}


def exclude_panels(directory, names):
    if Path(directory).name == "Textures":
        return LEGACY.intersection(names)
    return set()


def stage_art(destination):
    """Copy the bundled effect independently of the optional ReShade package."""
    for key in FILES:
        path = Path(destination) / key
        path.parent.mkdir(parents=True, exist_ok=True)
        data = (ROOT / key).read_bytes()
        if path.exists() and path.read_bytes() == data:
            continue
        with NamedTemporaryFile(dir=path.parent, delete=False) as temp:
            temp.write(data)
        try:
            os.replace(temp.name, path)
        finally:
            Path(temp.name).unlink(missing_ok=True)
        if path.read_bytes() != data:
            raise OSError(f"Failed to stage {path}")
