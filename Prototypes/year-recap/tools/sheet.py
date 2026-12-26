"""Pictures moments of a story on one sheet: sheet.py <name> <folder> <columns> <scale> page:second ... [-- width height]

Needs serve.py and browser.sh running, and ffmpeg. Writes to build.noindex/year-recap/."""
import subprocess
import sys
from pathlib import Path

tools = Path(__file__).resolve().parent
here = tools.parents[2] / 'build.noindex/year-recap'
here.mkdir(parents=True, exist_ok=True)
args = sys.argv[1:]
size = ['1080', '1920']
if '--' in args:
    cut = args.index('--')
    size = args[cut + 1:]
    args = args[:cut]
name, folder, cols, scale, *marks = args
moments = [f"demo.seek({m.replace(':', ',')})" if m[0].isdigit() else m for m in marks]
subprocess.run(['node', tools / 'shoot.mjs', name, folder + '/', *size, scale, *moments], cwd=here, check=True)
rows = -(-len(marks) // int(cols))
subprocess.run(['ffmpeg', '-v', 'error', '-y', '-framerate', '1', '-i', f'{name}/%04d.png', '-vf', f'tile={cols}x{rows}:padding=6:color=red', '-frames:v', '1', f'{name}.png'], cwd=here, check=True)
print(here / f'{name}.png')
