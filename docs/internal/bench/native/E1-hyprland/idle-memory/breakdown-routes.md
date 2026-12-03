### base-auto-r1 (after routes)

```text
class                                     maps   PSS MB  PrivD MB   RSS MB
anon:rw                                    121     56.8      56.8     56.8
lib:nvidia                                  83     55.0       7.4     59.3
binary                                       8     52.6       1.6     52.6
anon:[heap]                                  1     28.2      28.2     28.2
lib:libLLVM                                  5     21.5       1.3     24.7
lib:libvulkan_radeon                         5     10.8       0.4     11.4
lib:other                                  278      9.3       2.5     20.1
file:fonts                                   7      1.3       0.0      1.6
lib:libvulkan                                5      0.6       0.0      0.7
anon:stack                                   1      0.3       0.3      0.3
lib:libdrm_intel                             5      0.1       0.0      0.1
lib:libdrm_amdgpu                            5      0.0       0.0      0.1
lib:libdrm                                   5      0.0       0.0      0.1
```

### final-auto-r1 (after routes)

```text
class                                     maps   PSS MB  PrivD MB   RSS MB
lib:nvidia                                  83     55.0       7.4     59.2
binary                                       8     52.5       1.6     52.5
anon:rw                                    146     24.8      24.8     24.8
lib:libLLVM                                  5     21.5       1.3     24.7
anon:[heap]                                  1     14.9      14.9     14.9
lib:libvulkan_radeon                         5     10.8       0.4     11.4
lib:other                                  278      9.4       2.5     20.1
file:fonts                                   7      1.1       0.0      1.6
lib:libvulkan                                5      0.6       0.0      0.7
anon:stack                                   1      0.3       0.3      0.3
lib:libdrm_intel                             5      0.1       0.0      0.1
lib:libdrm                                   5      0.0       0.0      0.1
lib:libdrm_amdgpu                            5      0.0       0.0      0.1
```

### base-nvidia (after routes)

```text
class                                     maps   PSS MB  PrivD MB   RSS MB
lib:nvidia                                  83     97.5       8.7    101.8
anon:rw                                    119     63.0      63.0     63.0
driver:/dev/nvidia*                         59     61.7       1.3     61.7
binary                                       6     53.2       1.6     53.2
anon:[heap]                                  1     35.0      35.0     35.0
lib:libLLVM                                  5     21.5       1.3     24.7
lib:other                                  268      9.2       2.5     19.7
file:fonts                                   7      1.1       0.0      1.5
lib:libvulkan                                5      0.6       0.0      0.7
anon:stack                                   1      0.2       0.2      0.2
lib:libdrm_intel                             5      0.1       0.0      0.1
anon:ro                                     95      0.1       0.1      0.1
lib:libdrm_amdgpu                            5      0.0       0.0      0.1
```

### final-nvidia (after routes)

```text
class                                     maps   PSS MB  PrivD MB   RSS MB
lib:nvidia                                  83     97.3       8.7    101.6
driver:/dev/nvidia*                         59     61.7       4.2     61.7
binary                                       6     52.4       1.6     52.4
anon:rw                                    152     40.7      40.7     40.7
lib:libLLVM                                  5     21.7       1.3     24.9
anon:[heap]                                  1     17.6      17.6     17.6
lib:other                                  268      9.2       2.5     19.7
file:fonts                                   7      1.1       0.0      1.4
lib:libvulkan                                5      0.6       0.0      0.7
anon:stack                                   1      0.2       0.2      0.2
lib:libdrm_intel                             5      0.1       0.0      0.1
anon:ro                                     94      0.1       0.1      0.1
lib:libdrm_amdgpu                            5      0.0       0.0      0.1
```
