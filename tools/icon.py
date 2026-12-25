"""Draws the app icon: black rounded square with a hub of four coloured nodes."""
import os
from PIL import Image, ImageDraw

SIZE = 1024
img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=220, fill=(0, 0, 0, 255), outline=(48, 48, 58, 255), width=14)
c = SIZE // 2
nodes = [((250, 250), (217, 119, 87)), ((774, 250), (110, 168, 255)), ((250, 774), (118, 185, 0)), ((774, 774), (167, 139, 250))]
for (x, y), col in nodes:
    d.line([c, c, x, y], fill=col + (255,), width=40)
for (x, y), col in nodes:
    d.ellipse([x - 92, y - 92, x + 92, y + 92], fill=col + (255,))
d.ellipse([c - 165, c - 165, c + 165, c + 165], fill=(0, 0, 0, 255), outline=(245, 245, 250, 255), width=44)
d.ellipse([c - 52, c - 52, c + 52, c + 52], fill=(245, 245, 250, 255))
out = os.path.join(os.path.dirname(__file__), "..", "src-tauri", "icons")
img.resize((256, 256), Image.LANCZOS).save(os.path.join(out, "icon.png"))
img.save(os.path.join(out, "icon.ico"), sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
