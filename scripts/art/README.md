# Script tạo hình

Ba script này sửa mô hình CC0 gốc thành bản đang dùng trong `assets/`. Chỉ cần Python 3, không cần cài thêm gì.
Đầu vào là file của bản 0.4.0 (commit `bdd2824`), không phải file hiện tại. Chạy từ thư mục gốc của repo:

```sh
git show bdd2824:assets/wolf.glb > /tmp/wolf.glb
python3 scripts/art/wolf.py /tmp/wolf.glb assets/wolf.glb
```

| Script | File | Làm gì |
|---|---|---|
| `wolf.py` | `wolf.glb` | Làm mượt da, mọc lông, nanh, vuốt, tô màu |
| `nature.py` | `nature.glb` | Dựng lại các khóm cỏ |
| `flame.py` | `village.glb` | Dựng lại ngọn lửa của đuốc |

Hai script còn lại chạy y như vậy, chỉ thay tên. Chạy lại thì ra đúng file đang có. `glb.py` là phần đọc và ghi file dùng chung.
