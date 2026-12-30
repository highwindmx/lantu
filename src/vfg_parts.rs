// Pinned DEFLATE streams in NVIDIA VFX 0.2.1.0, x64 CUDA 12.
use super::Part;
pub(super) const PARTS: &[Part] = &[
    Part {
        name: "cudart64_12.dll",
        start: 88177,
        packed: 182129,
        size: 584304,
        hash: "3e9946360ba7b0e7bd730d77e4ca95a5977124a9ddc7cbdf1c57b66a871e91ce",
    },
    Part {
        name: "NVCVImage.dll",
        start: 197938289,
        packed: 466628,
        size: 3118192,
        hash: "b3ec1993e8393970ed19f7e34a9851560dea46659376ee9296a57a7e820337d8",
    },
    Part {
        name: "nvVFXVideoFrameGeneration.dll",
        start: 249444560,
        packed: 186232500,
        size: 208202352,
        hash: "1101955d455314ee7ed268d65c7351d40277b7232afde28518d2d91c256a3a56",
    },
    Part {
        name: "NVVideoEffects.dll",
        start: 435699723,
        packed: 52546,
        size: 105072,
        hash: "c0c6df9719de374df252fa43532f08c7e0d5e29bee30672ee552de0566c1331f",
    },
    Part {
        name: "NVIDIA-Open-Model-License-Agreements-24-10-2025.pdf",
        start: 435756989,
        packed: 74925,
        size: 79005,
        hash: "4d2fb590aa9b30c47f2058bff17291df7fa2aa0c1bd775a20703da9bb267cfab",
    },
    Part {
        name: "NVIDIA-Software-License-Agreement-2025.05.05.pdf",
        start: 435832040,
        packed: 179413,
        size: 186823,
        hash: "887d7381eed7cd2e6d9fbfa9c9bbda4e32df20bf506cff79dc5c8dae20ccc531",
    },
    Part {
        name: "product-specific-terms-for-nvidia-ai-products-2025.05.05.pdf",
        start: 436011591,
        packed: 64041,
        size: 66627,
        hash: "5c755ab1145deb6ce422c2d376f4c3adb55da9f6f2492f35e6d4759e7e3e5499",
    },
    Part {
        name: "ThirdPartyLicenses_VFX_SDK.txt",
        start: 436075740,
        packed: 521802,
        size: 1383377,
        hash: "207b323c79c8d73a1570378597b77dd6ce15d05d0391d9c4d1aef628490bbe70",
    },
    Part {
        name: "THIRD_PARTY.md",
        start: 436597634,
        packed: 4697,
        size: 13449,
        hash: "079c2cec811e34bbe321cd66578c7f1092c68550a5d0bfc5edd96f02e8fe68b8",
    },
];
