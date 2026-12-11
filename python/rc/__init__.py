"""EvidWeave 外部运行记录器（仅依赖 Python 标准库，不联网）。"""

from .recorder import RunRecorder, start

__all__ = ["RunRecorder", "start"]
