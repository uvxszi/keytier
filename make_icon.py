"""Generates assets/icon64.rgba (window icon) and assets/keytier.ico (exe icon)."""
from PIL import Image, ImageDraw

def draw(size):
    s = size * 4  # supersample
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    r = int(s * 0.22)
    d.rounded_rectangle([0, 0, s - 1, s - 1], radius=r, fill=(22, 24, 28, 255))
    # key cap
    m = int(s * 0.17)
    d.rounded_rectangle([m, m, s - m, s - m], radius=int(s * 0.12), fill=(37, 41, 48, 255),
                        outline=(61, 220, 132, 255), width=max(2, int(s * 0.045)))
    # stylised K
    g = (61, 220, 132, 255)
    w = int(s * 0.085)
    x0 = int(s * 0.36)
    top, bot = int(s * 0.31), int(s * 0.69)
    d.rectangle([x0, top, x0 + w, bot], fill=g)
    mid = (top + bot) // 2
    d.line([(x0 + w, mid), (int(s * 0.66), top)], fill=g, width=w)
    d.line([(x0 + w, mid), (int(s * 0.66), bot)], fill=g, width=w)
    return img.resize((size, size), Image.LANCZOS)

if __name__ == "__main__":
    import os
    here = os.path.dirname(os.path.abspath(__file__))
    out = os.path.join(here, "assets")
    os.makedirs(out, exist_ok=True)
    draw(64).tobytes()
    open(os.path.join(out, "icon64.rgba"), "wb").write(draw(64).convert("RGBA").tobytes())
    big = draw(256)
    big.save(os.path.join(out, "keytier.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    big.save(os.path.join(out, "keytier.png"))
    print("ok")
