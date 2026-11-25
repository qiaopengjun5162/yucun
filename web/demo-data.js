/* 由 web/fixture.json 生成：落地页自验演示用的示例链。 */
window.YUCUN_DEMO = {
  "_note": "示例数据，仅用于落地页的「自己验一遍」演示。不是任何真实客户的物品。",
  "item": {
    "id": "4b962e91-c2c8-418b-a0a1-da66bb561356",
    "code": "CW-2026-000001",
    "category": "guqin",
    "tier": "climate",
    "title": "蕉叶式古琴，2019",
    "state": "returned",
    "state_label": "已交还",
    "location_code": null,
    "seal_no": "CW-000137",
    "declared_value_cents": 2000000
  },
  "timeline": [
    {
      "seq": 1,
      "type": "pickup",
      "from_state": "created",
      "to_state": "picked",
      "from_location": null,
      "to_location": null,
      "operator": "乔鹏军",
      "note": "上门取走，封条 CW-000137 完好",
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594116,
      "to_location_id": null,
      "hash": "884591ea95e623de9b1b8e648286cf7d5cbea0df426649818764ec58ff083b3a",
      "evidence": [
        {
          "type": "photo",
          "file_key": null,
          "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
          "note": "取走前整体照",
          "captured_at": "2026-11-25 16:36:34"
        },
        {
          "type": "signature",
          "file_key": null,
          "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
          "note": "客户签字",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    },
    {
      "seq": 2,
      "type": "inbound",
      "from_state": "picked",
      "to_state": "in_hot",
      "from_location": null,
      "to_location": "HOT-SH-01",
      "operator": "仓管张某",
      "note": null,
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594126,
      "to_location_id": "66e95612-fca3-439a-91e7-7daed6029452",
      "hash": "d77304888386b2867c12f1c72981d470bd0797504f85db736fcce9dcc420c579",
      "evidence": [
        {
          "type": "photo",
          "file_key": null,
          "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
          "note": "上架照 A03",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    },
    {
      "seq": 3,
      "type": "transfer",
      "from_state": "in_hot",
      "to_state": "transferring",
      "from_location": null,
      "to_location": null,
      "operator": "司机李某",
      "note": "跨城调拨连云港",
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594128,
      "to_location_id": null,
      "hash": "b0b9fff24fd45043a56477c8b23ca95fdaca535e752ff2e5302125f36f972220",
      "evidence": [
        {
          "type": "photo",
          "file_key": null,
          "sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
          "note": "出库照",
          "captured_at": "2026-11-25 16:36:34"
        },
        {
          "type": "seal",
          "file_key": null,
          "sha256": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
          "note": "封条 CW-000138",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    },
    {
      "seq": 4,
      "type": "inbound",
      "from_state": "transferring",
      "to_state": "in_cold",
      "from_location": null,
      "to_location": "COLD-LYG-A-03",
      "operator": "仓管王某",
      "note": null,
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594130,
      "to_location_id": "c33a9a35-8cf5-4d92-abb7-0eed809328b9",
      "hash": "93f814d56d12450baec584b54028c2f71f4792733d2a7c313b2c57b67a00f9b9",
      "evidence": [
        {
          "type": "photo",
          "file_key": null,
          "sha256": "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
          "note": "冷仓入库照",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    },
    {
      "seq": 5,
      "type": "return_request",
      "from_state": "in_cold",
      "to_state": "returning",
      "from_location": null,
      "to_location": null,
      "operator": "客服小赵",
      "note": "客户申请取回",
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594131,
      "to_location_id": null,
      "hash": "eea0d55b9f7f4ffcd80f85654ac3b95835510685aa4cfe5294db530424ada180",
      "evidence": [
        {
          "type": "signature",
          "file_key": null,
          "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
          "note": "取回申请签字",
          "captured_at": "2026-11-25 16:36:34"
        },
        {
          "type": "photo",
          "file_key": null,
          "sha256": "2222222222222222222222222222222222222222222222222222222222222222",
          "note": "出库照",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    },
    {
      "seq": 6,
      "type": "hand_over",
      "from_state": "returning",
      "to_state": "returned",
      "from_location": null,
      "to_location": null,
      "operator": "乔鹏军",
      "note": "当面验收，封条完好",
      "occurred_at": "2026-11-25 16:36:34",
      "occurred_at_ms": 1795624594133,
      "to_location_id": null,
      "hash": "2e337b94c598c83f77e5808614b165783efbf89703c9d4c2474062e562848e22",
      "evidence": [
        {
          "type": "photo",
          "file_key": null,
          "sha256": "3333333333333333333333333333333333333333333333333333333333333333",
          "note": "验收照",
          "captured_at": "2026-11-25 16:36:34"
        },
        {
          "type": "signature",
          "file_key": null,
          "sha256": "4444444444444444444444444444444444444444444444444444444444444444",
          "note": "双方签字",
          "captured_at": "2026-11-25 16:36:34"
        }
      ]
    }
  ]
};
