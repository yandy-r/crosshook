| run            | phase   | PSS MB | anon MB | lvp memfd MB | NVIDIA fb MB |
| -------------- | ------- | ------ | ------- | ------------ | ------------ |
| base-auto-r1   | start   | 135.5  | 43.2    | 0.0          | None         |
| base-auto-r1   | routes  | 148.6  | 51.9    | 0.0          | None         |
| base-auto-r1   | scroll  | 147.7  | 51.1    | 0.0          | None         |
| base-auto-r1   | scroll2 | 148.1  | 51.5    | 0.0          | None         |
| base-auto-r2   | start   | 133.2  | 40.5    | 0.0          | None         |
| base-auto-r2   | routes  | 149.7  | 52.6    | 0.0          | None         |
| base-auto-r2   | scroll  | 148.4  | 51.3    | 0.0          | None         |
| base-auto-r2   | scroll2 | 149.0  | 51.9    | 0.0          | None         |
| base-lvp-r1    | start   | 254.9  | 66.8    | 69.5         | None         |
| base-lvp-r1    | routes  | 266.6  | 74.3    | 69.5         | None         |
| base-lvp-r1    | scroll  | 427.1  | 73.2    | 231.0        | None         |
| base-lvp-r1    | scroll2 | 427.9  | 74.1    | 231.0        | None         |
| base-lvp-r2    | start   | 250.4  | 67.2    | 64.9         | None         |
| base-lvp-r2    | routes  | 263.0  | 75.7    | 64.9         | None         |
| base-lvp-r2    | scroll  | 425.4  | 73.9    | 229.1        | None         |
| base-lvp-r2    | scroll2 | 426.1  | 74.7    | 229.1        | None         |
| base-lvp-r3    | start   | 253.6  | 70.3    | 65.2         | None         |
| base-lvp-r3    | routes  | 262.3  | 74.3    | 65.5         | None         |
| base-lvp-r3    | scroll  | 409.0  | 71.7    | 214.9        | None         |
| base-lvp-r3    | scroll2 | 409.8  | 72.4    | 214.9        | None         |
| base-nvidia-r1 | start   | 202.5  | 62.7    | 0.0          | 143          |
| base-nvidia-r1 | routes  | 213.2  | 69.1    | 0.0          | 143          |
| base-nvidia-r1 | scroll  | 214.4  | 68.8    | 0.0          | 271          |
| base-nvidia-r1 | scroll2 | 215.0  | 69.4    | 0.0          | 271          |
| pr-auto-r1     | start   | 136.7  | 39.4    | 0.0          | None         |
| pr-auto-r1     | routes  | 152.0  | 51.1    | 0.0          | None         |
| pr-auto-r1     | scroll  | 151.8  | 50.9    | 0.0          | None         |
| pr-auto-r1     | scroll2 | 152.6  | 51.7    | 0.0          | None         |
| pr-auto-r2     | start   | 137.1  | 39.5    | 0.0          | None         |
| pr-auto-r2     | routes  | 151.9  | 51.0    | 0.0          | None         |
| pr-auto-r2     | scroll  | 151.7  | 50.9    | 0.0          | None         |
| pr-auto-r2     | scroll2 | 152.4  | 51.6    | 0.0          | None         |
| pr-lvp-r1      | start   | 241.4  | 67.2    | 50.3         | None         |
| pr-lvp-r1      | routes  | 254.4  | 76.6    | 50.3         | None         |
| pr-lvp-r1      | scroll  | 292.6  | 75.2    | 89.9         | None         |
| pr-lvp-r1      | scroll2 | 293.4  | 76.1    | 89.9         | None         |
| pr-lvp-r2      | start   | 242.8  | 67.9    | 50.3         | None         |
| pr-lvp-r2      | routes  | 252.1  | 74.6    | 50.3         | None         |
| pr-lvp-r2      | scroll  | 291.2  | 74.0    | 90.0         | None         |
| pr-lvp-r2      | scroll2 | 292.0  | 74.8    | 90.0         | None         |
| pr-lvp-r3      | start   | 242.2  | 68.3    | 50.3         | None         |
| pr-lvp-r3      | routes  | 253.7  | 76.0    | 50.3         | None         |
| pr-lvp-r3      | scroll  | 292.5  | 75.2    | 89.9         | None         |
| pr-lvp-r3      | scroll2 | 293.3  | 76.0    | 89.9         | None         |
| pr-nvidia-r1   | start   | 202.0  | 57.5    | 0.0          | 127          |
| pr-nvidia-r1   | routes  | 217.9  | 69.3    | 0.0          | 127          |
| pr-nvidia-r1   | scroll  | 220.0  | 69.7    | 0.0          | 191          |
| pr-nvidia-r1   | scroll2 | 220.6  | 70.1    | 0.0          | 191          |

| build-renderer | phase   | runs | median PSS MB | median anon MB | median lvp memfd MB | median NVIDIA fb MB |
| -------------- | ------- | ---- | ------------- | -------------- | ------------------- | ------------------- |
| base-auto      | start   | 2    | 134.3         | 41.9           | 0.0                 | -                   |
| base-auto      | routes  | 2    | 149.1         | 52.2           | 0.0                 | -                   |
| base-auto      | scroll  | 2    | 148.1         | 51.2           | 0.0                 | -                   |
| base-auto      | scroll2 | 2    | 148.6         | 51.7           | 0.0                 | -                   |
| base-lvp       | start   | 3    | 253.6         | 67.2           | 65.2                | -                   |
| base-lvp       | routes  | 3    | 263.0         | 74.3           | 65.5                | -                   |
| base-lvp       | scroll  | 3    | 425.4         | 73.2           | 229.1               | -                   |
| base-lvp       | scroll2 | 3    | 426.1         | 74.1           | 229.1               | -                   |
| base-nvidia    | start   | 1    | 202.5         | 62.7           | 0.0                 | 143.0               |
| base-nvidia    | routes  | 1    | 213.2         | 69.1           | 0.0                 | 143.0               |
| base-nvidia    | scroll  | 1    | 214.4         | 68.8           | 0.0                 | 271.0               |
| base-nvidia    | scroll2 | 1    | 215.0         | 69.4           | 0.0                 | 271.0               |
| pr-auto        | start   | 2    | 136.9         | 39.5           | 0.0                 | -                   |
| pr-auto        | routes  | 2    | 151.9         | 51.0           | 0.0                 | -                   |
| pr-auto        | scroll  | 2    | 151.8         | 50.9           | 0.0                 | -                   |
| pr-auto        | scroll2 | 2    | 152.5         | 51.7           | 0.0                 | -                   |
| pr-lvp         | start   | 3    | 242.2         | 67.9           | 50.3                | -                   |
| pr-lvp         | routes  | 3    | 253.7         | 76.0           | 50.3                | -                   |
| pr-lvp         | scroll  | 3    | 292.5         | 75.2           | 89.9                | -                   |
| pr-lvp         | scroll2 | 3    | 293.3         | 76.0           | 89.9                | -                   |
| pr-nvidia      | start   | 1    | 202.0         | 57.5           | 0.0                 | 127.0               |
| pr-nvidia      | routes  | 1    | 217.9         | 69.3           | 0.0                 | 127.0               |
| pr-nvidia      | scroll  | 1    | 220.0         | 69.7           | 0.0                 | 191.0               |
| pr-nvidia      | scroll2 | 1    | 220.6         | 70.1           | 0.0                 | 191.0               |
