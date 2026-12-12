# Vespera 0.1.1 界面与动效

[六格循环预览](controls.html) 可直接用浏览器打开。系统开启减少动态效果时停在第一帧。预览使用独立的 HTML，生产面板不会载入演示代码。

## 布局与材质

默认主题使用苹果灰 `#EFEFF4` 画布、白色 `#FFFFFF` 表面、正文 `#1D1D1F` 和主色 `#3291FF`。管理员已设置的主题色、背景、圆角和 Logo 优先。深色模式使用深灰表面与浅色文字。

| 对象 | 尺寸与处理 |
| --- | --- |
| 紧凑按钮、图标按钮、开关 | 高 32 px，开关宽 56 px，滑块直径 28 px |
| 表单、搜索、分段控件 | 高 40 px，分段选区高 32 px，内外留边共 8 px |
| 登录主操作 | 高 48 px |
| 并排控件 | 间距至少 8 px，摘要卡桌面间距 12 px、手机 8 px |
| 导航、弹窗与浮层 | 半透明背景、24 px 模糊和 160% 饱和度，减少透明度时回退到实色 |
| 节点和摘要卡 | 细边、顶部内高光和柔和投影。持续更新的数据区不做逐卡背景模糊 |

Logo 以 V 形双折面和四角星组成。默认导航图标、登录页、关于页和浏览器标签共用 [SVG](../../web/public/favicon.svg)。

## 交互

参考 [Liquid Glass UI](https://liquidglass.onemorethink.dev/docs) 的[按钮](https://liquidglass.onemorethink.dev/docs/button)、[分段](https://liquidglass.onemorethink.dev/docs/tabs)、[开关](https://liquidglass.onemorethink.dev/docs/switch)、[滑块](https://liquidglass.onemorethink.dev/docs/slider)和[搜索](https://liquidglass.onemorethink.dev/docs/search)。参考实现使用 WebGL2，面板采用 CSS 材质与 Motion 弹簧，省去逐个控件的背景采样。下列参数按本项目要求选取。

单位质量下，刚度 k = ω²，阻尼 c = 2ωζ。按钮在指针按下时响应，离开或取消时回弹。每个轴保留自身的运动速度，连续输入可以改变目标。键盘焦点保留轮廓，减少动态效果时禁用按钮形变和数字滚动。

| 动作 | ω | ζ | k | c |
| --- | ---: | ---: | ---: | ---: |
| 按压与选区移动 | 16 | 0.60 | 256 | 19.20 |
| 悬停 X | 17 | 0.42 | 289 | 14.28 |
| 悬停 Y | 12 | 0.34 | 144 | 8.16 |

## 六格演示

按行从左至右依次为开关切换、分段切换、音量拖动、Continue 按压、Get Started 悬停、搜索框聚焦。各动作回到原位形成循环。白与灰交替，无分隔线和数值标注。

以 720 × 720 CSS px、设备像素比 3 打开 `controls.html?export`，调用 `draw(i / 60)` 取样。先检查第 0、39、106、157 和 359 帧，再导出第 0 至 359 帧。画面为 2160 × 2160，每格 1080 × 720，60 fps，6 秒。MP4 播放器需要启用循环，HTML 默认循环。
