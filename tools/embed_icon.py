import ctypes
import struct
import sys
from pathlib import Path

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
BeginUpdateResourceW = kernel32.BeginUpdateResourceW
BeginUpdateResourceW.argtypes = [ctypes.c_wchar_p, ctypes.c_bool]
BeginUpdateResourceW.restype = ctypes.c_void_p

UpdateResourceW = kernel32.UpdateResourceW
UpdateResourceW.argtypes = [
    ctypes.c_void_p,
    ctypes.c_void_p,
    ctypes.c_void_p,
    ctypes.c_uint16,
    ctypes.c_void_p,
    ctypes.c_uint32,
]
UpdateResourceW.restype = ctypes.c_bool

EndUpdateResourceW = kernel32.EndUpdateResourceW
EndUpdateResourceW.argtypes = [ctypes.c_void_p, ctypes.c_bool]
EndUpdateResourceW.restype = ctypes.c_bool

RT_ICON = ctypes.c_void_p(3)
RT_GROUP_ICON = ctypes.c_void_p(14)
LANG_NEUTRAL = 0


def embed_icon(exe_path: str, ico_path: str):
    data = Path(ico_path).read_bytes()
    reserved, img_type, count = struct.unpack_from("<HHH", data, 0)
    assert reserved == 0 and img_type == 1 and count > 0, "Invalid ICO file"

    handle = BeginUpdateResourceW(exe_path, False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())

    group_entries = []
    offset = 6
    for idx in range(count):
        width, height, color_count, res, planes, bit_count, bytes_in_res, image_offset = struct.unpack_from(
            "<BBBBHHII", data, offset
        )
        offset += 16
        icon_id = idx + 1
        img_bytes = data[image_offset : image_offset + bytes_in_res]
        buf = ctypes.create_string_buffer(img_bytes, len(img_bytes))
        ok = UpdateResourceW(
            handle,
            RT_ICON,
            ctypes.c_void_p(icon_id),
            LANG_NEUTRAL,
            buf,
            len(img_bytes),
        )
        if not ok:
            EndUpdateResourceW(handle, True)
            raise ctypes.WinError(ctypes.get_last_error())

        # GRPICONDIRENTRY (14 bytes, last field is uint16 nID)
        group_entries.append(
            struct.pack("<BBBBHHIH", width, height, color_count, res, planes, bit_count, bytes_in_res, icon_id)
        )

    grp_data = struct.pack("<HHH", 0, 1, count) + b"".join(group_entries)
    grp_buf = ctypes.create_string_buffer(grp_data, len(grp_data))
    ok = UpdateResourceW(
        handle,
        RT_GROUP_ICON,
        ctypes.c_void_p(1),
        LANG_NEUTRAL,
        grp_buf,
        len(grp_data),
    )
    if not ok:
        EndUpdateResourceW(handle, True)
        raise ctypes.WinError(ctypes.get_last_error())

    if not EndUpdateResourceW(handle, False):
        raise ctypes.WinError(ctypes.get_last_error())
    print(f"Embedded {count} icon frames into {exe_path}")


if __name__ == "__main__":
    embed_icon(sys.argv[1], sys.argv[2])
