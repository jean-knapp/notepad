# Regenerates app.ico (original artwork: a spiral notepad).
from PIL import Image, ImageDraw
S = 256
im = Image.new('RGBA', (S, S))
d = ImageDraw.Draw(im)
d.rounded_rectangle((40, 28, 216, 244), 20, fill=(232, 141, 60, 255))
d.rounded_rectangle((40, 28, 216, 230), 20, fill=(92, 201, 232, 255))
for y in (84, 124, 164):
    d.rounded_rectangle((72, y, 184, y + 16), 8, fill=(22, 108, 140, 255))
for x in range(68, 200, 40):
    d.rounded_rectangle((x, 12, x + 16, 52), 8, fill=(40, 70, 90, 255))
im.save('app.ico', sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (48, 48)])
