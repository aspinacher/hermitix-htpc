$ErrorActionPreference = "Continue"
$base = "http://10.110.120.10:18081"
$login = Invoke-RestMethod -Uri "$base/api/auth/login" -Method POST -ContentType "application/json" -Body (@{username="regprobe";password="Probe#2026pass"} | ConvertTo-Json) -TimeoutSec 12
$H = @{ Authorization = "Bearer $($login.data.access)" }
function C([string]$label,[string]$method,[string]$url,$body) {
    try {
        if ($body) {
            $r = Invoke-WebRequest -Uri $url -Method $method -Headers $H -ContentType "application/json" -Body ($body | ConvertTo-Json) -UseBasicParsing -TimeoutSec 15
        } else {
            $r = Invoke-WebRequest -Uri $url -Method $method -Headers $H -UseBasicParsing -TimeoutSec 15
        }
        Write-Host "$label => $($r.StatusCode) $($r.Content)"
        return $r.Content
    } catch {
        if ($_.Exception.Response) {
            $code = [int]$_.Exception.Response.StatusCode
            $sr = New-Object System.IO.StreamReader($_.Exception.Response.GetResponseStream())
            $msg = $sr.ReadToEnd()
            Write-Host "$label => $code $msg"
            return $msg
        }
        Write-Host "$label => ERR $($_.Exception.Message)"
        return $null
    }
}
$g = C "C1-create-gallery" POST "$base/api/vision/galleries" @{name="__tag_probe"}
$gid = ($g | ConvertFrom-Json).data.id
Write-Host "GALLERY_ID=$gid"
if (-not $gid) { Write-Host "FATAL"; exit 1 }
$tag = C "C2-create-tag" POST "$base/api/vision/gallery/$gid/tags" @{name="冒烟标签"}
$tid = ($tag | ConvertFrom-Json).data.id
Write-Host "TAG_ID=$tid"
C "C3-list-tags" GET "$base/api/vision/gallery/$gid/tags" $null
C "N1-empty-name" POST "$base/api/vision/gallery/$gid/tags" @{name=""}
C "N2-comma-name" POST "$base/api/vision/gallery/$gid/tags" @{name="a,b"}
C "C4-delete-tag" DELETE "$base/api/vision/tag/$tid" $null
C "C5-list-after-delete" GET "$base/api/vision/gallery/$gid/tags" $null
C "N3-delete-unknown" DELETE "$base/api/vision/tag/no-such-tag" $null
C "C6-delete-gallery" DELETE "$base/api/vision/gallery/$gid" $null